//! Round-7 Lore-Accurate 3951 BBY Sidequest: **"The Iziz Ecological Charter"**
//! for Queen Talia's Onderon Diplomat (`ond_dip` in `204tel` Citadel Station Residential 082 West).
//!
//! 100% clean-room original writing and Rust implementation; zero retail KOTOR II files modified.
//!
//! ## Architecture & Narrative
//! - **Vanilla Preservation:** Preserves ALL 6 retail `ond_dip.dlg` entries (`204ond_dip001`..`006`)
//!   and ALL 5 retail replies verbatim (including post-Vaklu recall gated on `506OND_End == 2`),
//!   seamlessly extending `ond_dip`'s conversation via `register_custom_dlg("ond_dip", ...)`.
//! - **Investigation (`207tel` Citadel Cantina + optional `209tel` Czerka Offices):**
//!   - `pr_ond_courier` (*Daro Krell -- Vaklu Courier*) stands in an unobstructed Cantina alcove at
//!     `[14.50, -16.50, 10.2005]` (`room 207tel_1`, metal floor, >= 4.15 m clear of all objects).
//!   - `pr_ond_relay` (*Tampered Diplomatic Relay*, `PLC_commPanel` row `292`) stands in the
//!     publicly accessible Czerka Offices foyer at `[6.00, -27.20, 0.0000]` (`room 209telv`,
//!     >= 3.56 m clear of all objects, never locked behind Ithorian/Czerka quest doors).
//!   - Multiple KOTOR II RPG paths: `[Persuade]`, `[Awareness]`, `[Force Persuade]`, `[Computer Use]`,
//!     `[Bribe]`, `[Threaten / Dark Side]`, plus combat-defeat recovery via `on_creature_defeated`.
//! - **4 Resolutions + Reactive Post-Onderon Epilogue (`506OND_End`):**
//!   - Light Side: restore Queen Talia's authentic Charter (`+8 LS`, `750 XP`, `500 cr`, `a_helmet_11`
//!     *Regal Visor*, Kreia influence tracked via `PR_KREIA_INF_ABS`).
//!   - Neutral / Pragmatic ("The Grey Path"): quietly counter-amend & leverage Czerka's blackmail
//!     without public Senate scandal (`0` alignment shift, `750 XP`, `650 cr`, `a_helmet_11` *Regal
//!     Visor*, `+6` Kreia Influence accumulating into `PR_KREIA_INF_ABS`).
//!   - Dark Side: extort Envoy Valis / broker the forged Charter (`+8 DS`, `750 XP`, `1,200 cr`,
//!     Kreia influence delta tracked via `PR_KREIA_INF_ABS`).
//!   - Post-Onderon Epilogue (`506OND_End == 1` Talia vs `506OND_End == 2` Vaklu): reacts dynamically
//!     to both the Onderon Civil War winner and how the Exile resolved the Charter.
//! - **Persistence & Journal:** Uses `<= 21`-byte `KIND_NUMBER` globals (`PR_OND_DIP_Q`,
//!   `PR_OND_DIP_CLUE`, `PR_OND_DIP_END`) and native Quests-tab journal entries (`pr_ond_dip`).

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::script::Runner;

// --- Persistent Globals (`<= 21` ASCII bytes for `GLOBALVARS.res`) ----------------------------------

/// Quest stage (`0` = untouched, `1` = accepted, `2` = cypher recovered, `3` = resolved).
pub const GLOBAL_OND_DIP_Q: &str = "PR_OND_DIP_Q";
/// Clue bitmask (`1` = 209tel relay decrypted, `2` = cypher recovered, `4` = forged addendum proof, `8` = post-Onderon epilogue heard).
pub const GLOBAL_OND_DIP_CLUE: &str = "PR_OND_DIP_CLUE";
/// Resolution code (`0` = unresolved, `1` = Light Side, `2` = Neutral/Grey Path, `3` = Dark Side).
pub const GLOBAL_OND_DIP_END: &str = "PR_OND_DIP_END";

pub const Q_UNTOUCHED: u8 = 0;
pub const Q_ACCEPTED: u8 = 1;
pub const Q_CYPHER_FOUND: u8 = 2;
pub const Q_RESOLVED: u8 = 3;

pub const CLUE_RELAY_DECRYPTED: u8 = 1 << 0;
pub const CLUE_CYPHER_RECOVERED: u8 = 1 << 1;
pub const CLUE_FORGED_ADDENDUM: u8 = 1 << 2;
pub const CLUE_EPILOGUE_HEARD: u8 = 1 << 3;

pub const END_NONE: u8 = 0;
pub const END_LIGHT: u8 = 1;
pub const END_NEUTRAL: u8 = 2;
pub const END_DARK: u8 = 3;

/// Custom Journal plot tag rendered automatically by `gui_journal.rs` via `phase_a::custom_journal_entry`.
pub const JRL_OND_DIP: &str = "pr_ond_dip";
/// `planetary.2da` row `9` (`Telos`) for the Journal planet header.
const PLANET_TELOS: i32 = 9;

// --- Tags, Templates, Dialogues & Script Names (`<= 16` ASCII bytes) --------------------------------

pub const TAG_OND_DIP: &[u8] = b"ond_dip";
pub const TAG_OND_COURIER: &[u8] = b"pr_ond_courier";
pub const TAG_OND_RELAY: &[u8] = b"pr_ond_relay";

pub const DLG_OND_DIP: &str = "ond_dip";
pub const DLG_OND_COURIER: &str = "pr_ond_cour";
pub const DLG_OND_RELAY: &str = "pr_ond_relay";

const S_OBJ_COUR_TALK: &str = "pr_od_ctalk";
const S_OBJ_RELAY_USE: &str = "pr_od_ruse";

// Conditionals (<= 16 bytes)
const S_VAKLU_WIN: &str = "pr_od_vaklu";
const S_TALIA_WIN: &str = "pr_od_talia";
const S_CAN_START: &str = "pr_od_cstart";
const S_IS_ACTIVE: &str = "pr_od_isact";
const S_HAS_CYPHER: &str = "pr_od_hascyp";
const S_IS_DONE_PRE: &str = "pr_od_dnpre";
const S_IS_DONE_TAL: &str = "pr_od_dntal";
const S_IS_DONE_VAK: &str = "pr_od_dnvak";
const S_END_IS_LS: &str = "pr_od_endls";
const S_END_IS_NEU: &str = "pr_od_endneu";
const S_END_IS_DS: &str = "pr_od_endds";
const S_HAS_RELAY: &str = "pr_od_hasrel";
const S_NO_RELAY: &str = "pr_od_norel";
const S_CHK_PERS: &str = "pr_od_cpers";
const S_CHK_AWR: &str = "pr_od_cawr";
const S_CHK_FPERS: &str = "pr_od_cfpers";
const S_CHK_COMP: &str = "pr_od_ccomp";
const S_CAN_BRIBE: &str = "pr_od_cbribe";

// Actions (<= 16 bytes)
const S_ACT_ACCEPT: &str = "pr_od_acc";
const S_ACT_C_PEACE: &str = "pr_od_cpeace";
const S_ACT_C_BRIBE: &str = "pr_od_cbrib";
const S_ACT_C_DARK: &str = "pr_od_cdark";
const S_ACT_C_FIGHT: &str = "pr_od_cfight";
const S_ACT_R_COMP: &str = "pr_od_rcomp";
const S_ACT_R_AWR: &str = "pr_od_rawr";
const S_ACT_R_BASIC: &str = "pr_od_rbas";
const S_ACT_RES_LS: &str = "pr_od_resls";
const S_ACT_RES_NEU: &str = "pr_od_resneu";
const S_ACT_RES_DS: &str = "pr_od_resds";
const S_ACT_EPI_MARK: &str = "pr_od_epimk";

// --- Verified Coordinates, Appearances, Skills & Rewards --------------------------------------------

/// Verified walkable unobstructed prominent lounge bay in `207tel` Citadel Station Cantina
/// (`room 207tel_1`, face 69, material `10 Metal`, `Z = 10.2005`, >= 1.0 m walkable clearance in
/// every direction, >= 3.09 m clear of every vanilla NPC/placeable, direct sightline from the
/// main Cantina walkway & Gaming Room archway).
pub const CANTINA_COURIER_POS: [f32; 3] = [13.80, -20.20, 10.2005];
pub const CANTINA_COURIER_YAW: f32 = -2.55;
/// Legacy corner position from the initial Round-7 release (auto-migrated in-place on load).
const LEGACY_CANTINA_COURIER_POS: [f32; 2] = [14.50, -16.50];
pub const COURIER_DISPLAY_NAME: &str = "Daro Krell (Vaklu Courier)";

/// Verified walkable unobstructed spot flush against the North wall of `209tel` Czerka Offices
/// public foyer (`room 209telv`, material `10 Metal`, `Z = 0.0000`), completely out of the
/// central corridor and >= 3.8 m clear of every vanilla object & door (`Door_20` at `[6.50, -28.89]`)!
pub const CZERKA_RELAY_POS: [f32; 3] = [5.80, -21.55, 0.0000];
pub const CZERKA_RELAY_YAW: f32 = std::f32::consts::PI;
/// Legacy pre-fix foyer hallway position that blocked the corridor in front of `Door_20`.
const LEGACY_CZERKA_RELAY_POS: [f32; 2] = [6.00, -27.20];

/// `appearance.2da` row `474` (`Onderon_Commoner_Mal_03`, distinct from `ond_dip` row `472`).
const APP_VAKLU_COURIER: u16 = 474;
/// `placeables.2da` row `292` (`PLC_commPanel`, upgraded Telos Communications Console!).
const PLC_APP_COMM_PANEL: u32 = 292;

/// Retail KOTOR II diplomatic heirloom reward (`a_helmet_11` -- *Regal Visor*, WIS/CHA voice-module
/// headgear explicitly described as employed in diplomatic situations!).
pub const ITEM_REGAL_VISOR: &str = "a_helmet_11";

const SKILL_COMPUTER_USE: u8 = 0;
const SKILL_AWARENESS: u8 = 3;
const SKILL_PERSUADE: u8 = 4;

/// Retail `spells.2da` rows for Affect Mind (`6`) and Dominate Mind (`14`).
const SPELL_AFFECT_MIND: i32 = 6;
const SPELL_DOMINATE_MIND: i32 = 14;

const FACTION_HOSTILE_1: u32 = 1;
const FACTION_STANDARD_NEUTRAL: u32 = 5;
const ALIGN_LIGHT: i32 = 2;
const ALIGN_DARK: i32 = 3;

const BRIBE_COST: u32 = 150;
const XP_CLUE: i32 = 150;
const XP_CLUE_MINOR: i32 = 100;
const XP_RESOLVE: i32 = 750;
const CREDITS_LIGHT: i32 = 500;
const CREDITS_NEUTRAL: i32 = 650;
const CREDITS_DARK: i32 = 1200;

// --- Globals & State Helpers ------------------------------------------------------------------------

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    for g in [GLOBAL_OND_DIP_Q, GLOBAL_OND_DIP_CLUE, GLOBAL_OND_DIP_END] {
        ensure_number_global(runner, g);
    }
}

pub fn get_global(runner: &Runner, name: &str) -> u8 {
    globals::get_value_number(&runner.server.globals, name.as_bytes()).1
}

pub fn set_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(runner, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
}

fn active_module_lower(runner: &Runner) -> String {
    let m = if !runner.server.module.name.is_empty() {
        &runner.server.module.name
    } else {
        &runner.server.module.entry_area
    };
    m.trim().to_ascii_lowercase()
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
    if name.is_empty() { [0; 16] } else { res_from_text(name.as_bytes()) }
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

// --- Custom Journal Entries (`gui_journal.rs` via `phase_a::custom_journal_entry`) ------------------

/// Resolves **"The Iziz Ecological Charter"** journal entries for `gui_journal.rs` and live toasts.
pub fn custom_journal_entry(plot_id: &str, state: i64) -> Option<(&'static str, &'static str, bool, i32)> {
    if !plot_id.eq_ignore_ascii_case(JRL_OND_DIP) {
        return None;
    }
    let (body, done) = match state {
        10 => (
            "Objective: Track down Vaklu separatist courier Daro Krell in the Citadel Station Cantina (near the main lounge archway toward the gaming room) -- and optionally inspect the tampered diplomatic relay in the Czerka Offices foyer -- to recover Queen Talia's stolen Royal Signet Cypher.\n\n\
             Envoy Loran Valis, Queen Talia's diplomat outside the Ithorian Compound in Residential 082 West, confided that someone stole his Royal Signet Cypher and spliced Vaklu tariff riders and Czerka exclusivity clauses into the Iziz-Ithorian Ecological Charter.",
            false,
        ),
        20 => (
            "Objective: Confront Vaklu courier Daro Krell inside the Citadel Station Cantina (near the main lounge archway toward the gaming room) and recover Queen Talia's stolen Royal Signet Cypher before the forged charter reaches Coruscant.\n\n\
             You traced the tampered diplomatic relay in the Czerka Offices foyer and uncovered routing logs linking Czerka liaisons to General Vaklu's separatist courier waiting in the Cantina.",
            false,
        ),
        30 => (
            "Objective: Return to Onderon Diplomat Loran Valis outside the Ithorian Compound in Citadel Station Residential 082 West to decide the fate of the Iziz Ecological Charter.\n\n\
             You have recovered Queen Talia's stolen Royal Signet Cypher along with proof of the Vaklu-Czerka charter tampering.",
            false,
        ),
        40 => (
            "You returned the authentic Royal Signet Cypher to Envoy Loran Valis and exposed the Vaklu-Czerka forgery to the Ithorians and the Republic Senate. Telos's Onderon ecological shipments are secure, and Valis rewarded you with credits and a ceremonial Iziz Regal Visor.",
            true,
        ),
        50 => (
            "Rather than provoke a public Senate scandal against Queen Talia, you worked with Envoy Loran Valis to quietly counter-amend the forged riders and bind Czerka's own collusion logs into the charter's audit escrow. The shipments will proceed undisturbed, and Kreia approved of your political restraint.",
            true,
        ),
        60.. => (
            "You turned Queen Talia's stolen Royal Signet Cypher and the Vaklu-Czerka forgery into personal profit, squeezing Envoy Loran Valis and brokering the compromised charter for a hefty credit payout.",
            true,
        ),
        _ => (
            "Speak with Queen Talia's Onderon Diplomat outside the Ithorian Compound in Citadel Station Residential 082 West.",
            false,
        ),
    };
    Some(("The Iziz Ecological Charter", body, done, PLANET_TELOS))
}

fn advance_journal(runner: &mut Runner, state: i32) {
    let plot_exo = Some(JRL_OND_DIP.as_bytes().to_vec());
    let _ = crate::journal::advance(&mut runner.server, &plot_exo, state, false);
}

/// Expected `pr_ond_dip` journal state for the current persistent globals (`None` if untouched).
fn expected_journal_state(runner: &Runner) -> Option<i32> {
    match get_global(runner, GLOBAL_OND_DIP_Q) {
        Q_UNTOUCHED => None,
        Q_ACCEPTED => {
            if (get_global(runner, GLOBAL_OND_DIP_CLUE) & CLUE_RELAY_DECRYPTED) != 0 {
                Some(20)
            } else {
                Some(10)
            }
        }
        Q_CYPHER_FOUND => Some(30),
        Q_RESOLVED => Some(match get_global(runner, GLOBAL_OND_DIP_END) {
            END_NEUTRAL => 50,
            END_DARK => 60,
            _ => 40,
        }),
        _ => None,
    }
}

/// Save-migration healer for existing live saves where `pr_ond_dip` was frozen at `state <= 0`
/// before `journal::sync_missing_category_state` supported custom plots absent from retail
/// `global.jrl`. Runs idempotently on every area/save load via `ensure_module_hooks`.
pub fn reconcile_journal(runner: &mut Runner) {
    let Some(want) = expected_journal_state(runner) else {
        return;
    };
    let plot_exo = Some(JRL_OND_DIP.as_bytes().to_vec());
    let cur = runner
        .server
        .party
        .journal
        .find(&plot_exo)
        .map(|i| runner.server.party.journal.entries[i].state);
    if cur != Some(want) {
        let _ = crate::journal::advance(&mut runner.server, &plot_exo, want, true);
    }
}

// --- Reward, Skill & Companion Helpers --------------------------------------------------------------

fn pc_gold(runner: &Runner) -> u32 {
    if let Some(t) = runner.server.party.table.as_ref() {
        return t.credits.max(0) as u32;
    }
    crate::disturbances::exile_pc(runner)
        .and_then(|id| runner.creature_of(id))
        .map_or(0, |c| c.data.gold)
}

fn adjust_pc_gold(runner: &mut Runner, owner: u32, delta: i32) -> bool {
    if delta == 0 {
        return true;
    }
    if delta < 0 {
        let need = delta.unsigned_abs();
        if pc_gold(runner) < need {
            return false;
        }
        if let Some(t) = runner.server.party.table.as_mut() {
            t.credits = (t.credits - i64::from(need)).max(0);
        }
        if let Some(exile) = crate::disturbances::exile_pc(runner)
            && let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
        {
            c.data.gold = c.data.gold.saturating_sub(need);
        }
        return true;
    }
    if let Some(exile) = crate::disturbances::exile_pc(runner) {
        let _ = runner.engine_call("GiveGoldToCreature", &[Value::Object(exile), Value::Int(delta)], owner);
        if runner.server.party.table.is_none()
            && let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
        {
            c.data.gold = c.data.gold.saturating_add(delta as u32);
        }
    }
    true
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

/// Adjusts Kreia's influence (`NPC_KREIA = 6`) cleanly while accumulating `|delta|` into
/// `PR_KREIA_INF_ABS` (`party_world::record_kreia_influence_delta`) and pushing authentic
/// Influence Gained (`9`) / Influence Lost (`10`) summary notices!
fn adjust_kreia_influence(runner: &mut Runner, delta: i32) {
    if delta == 0 {
        return;
    }
    let idx = crate::party_world::NPC_KREIA as usize;
    let prev_raw = if let Some(table) = runner.server.party.table.as_mut() {
        if table.influence.len() <= idx {
            table.influence.resize(12, -1);
        }
        let prev = table.influence[idx] as i32;
        let cur = if prev < 0 { 50 } else { prev.clamp(0, 100) };
        table.influence[idx] = i64::from((cur + delta).clamp(0, 100));
        runner
            .server
            .summary_events
            .push((if delta > 0 { 9 } else { 10 }, crate::party_world::NPC_KREIA as u32));
        prev
    } else {
        50
    };
    crate::party_world::record_kreia_influence_delta(runner, prev_raw, delta);
}

fn active_speaker(runner: &Runner) -> Option<u32> {
    let controlled = runner.server.party.controlled_creature();
    if runner.creature_of(controlled).is_some() {
        Some(controlled)
    } else {
        crate::disturbances::exile_pc(runner)
    }
}

fn speaker_skill_at_least(runner: &mut Runner, skill: u8, dc: i32) -> bool {
    use tsl_world::rules::Rules as _;
    let Some(s) = active_speaker(runner) else {
        return false;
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
    i32::from(rank) >= dc
}

fn speaker_has_force_persuade(runner: &Runner) -> bool {
    let Some(speaker) = active_speaker(runner) else {
        return false;
    };
    let Some(c) = runner.creature_of(speaker) else {
        return false;
    };
    let r = &c.data.stats.rules;
    let count = usize::from(r.class_count).min(r.classes.len());
    r.classes[..count].iter().any(|cl| {
        cl.known
            .iter()
            .any(|list| list.contains(&SPELL_AFFECT_MIND) || list.contains(&SPELL_DOMINATE_MIND))
    }) || r
        .spell_like
        .iter()
        .any(|sl| sl.spell as i32 == SPELL_AFFECT_MIND || sl.spell as i32 == SPELL_DOMINATE_MIND)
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

// --- Combat Defeat Hook (Classic & Redeemed Combat via `phase_b::on_creature_defeated`) -------------

/// If the player fights and defeats `pr_ond_courier` in `207tel`, automatically recovers Queen
/// Talia's Royal Signet Cypher so the sidequest never softlocks.
pub fn on_creature_defeated(runner: &mut Runner, id: u32) {
    let Some(tag) = runner.creature_of(id).map(|c| c.data.object.tag.clone()) else {
        return;
    };
    if !tag.eq_ignore_ascii_case(TAG_OND_COURIER) {
        return;
    }
    ensure_globals(runner);
    if get_global(runner, GLOBAL_OND_DIP_Q) < Q_CYPHER_FOUND {
        set_global(runner, GLOBAL_OND_DIP_Q, Q_CYPHER_FOUND);
        let clues = get_global(runner, GLOBAL_OND_DIP_CLUE) | CLUE_CYPHER_RECOVERED | CLUE_FORGED_ADDENDUM;
        set_global(runner, GLOBAL_OND_DIP_CLUE, clues);
        award_xp(runner, id, XP_CLUE);
        advance_journal(runner, 30);
    }
}

// --- Custom Object & Dialogue Script Dispatchers ----------------------------------------------------

pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    let dlg = match name {
        S_OBJ_COUR_TALK => DLG_OND_COURIER,
        S_OBJ_RELAY_USE => DLG_OND_RELAY,
        _ => return false,
    };
    register_dialogues(runner);
    let Some(speaker) = active_speaker(runner) else {
        return true;
    };
    let mut quiet = crate::script::Quiet;
    // `S_OBJ_COUR_TALK` runs as a creature's `ScriptDialogue` (`c.scripts[7]`) during
    // `Event::Dialogue` (when `AIActionDialogObject` has already raised `gui_state = 1` and
    // `action_conversation = true`), so it MUST invoke `BeginConversation` (matching vanilla
    // `k_hen_dialogue01`) rather than `ActionStartConversation`! `S_OBJ_RELAY_USE` runs as a
    // placeable's `OnUsed` (`p.scripts[12]`) once the player is already in use range, so
    // `BeginConversation` / direct `dialogue::start` opens the console dialogue immediately.
    if crate::dialogue::begin(runner, &mut quiet, self_object, dlg, speaker) == 0
        && crate::dialogue::running(runner).is_none()
    {
        let _ = crate::dialogue::start(runner, &mut quiet, self_object, speaker, dlg, 0);
    }
    true
}

pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        // --- Conditionals ---
        S_VAKLU_WIN => Some(Some(i32::from(get_global(runner, "506OND_End") == 2))),
        S_TALIA_WIN => Some(Some(i32::from(get_global(runner, "506OND_End") == 1))),
        S_CAN_START => Some(Some(i32::from(
            get_global(runner, GLOBAL_OND_DIP_Q) == Q_UNTOUCHED
                && get_global(runner, "506OND_End") != 2,
        ))),
        S_IS_ACTIVE => Some(Some(i32::from(get_global(runner, GLOBAL_OND_DIP_Q) == Q_ACCEPTED))),
        S_HAS_CYPHER => Some(Some(i32::from(get_global(runner, GLOBAL_OND_DIP_Q) == Q_CYPHER_FOUND))),
        S_IS_DONE_PRE => Some(Some(i32::from(
            get_global(runner, GLOBAL_OND_DIP_Q) == Q_RESOLVED
                && get_global(runner, "506OND_End") == 0,
        ))),
        S_IS_DONE_TAL => Some(Some(i32::from(
            get_global(runner, GLOBAL_OND_DIP_Q) == Q_RESOLVED
                && get_global(runner, "506OND_End") == 1,
        ))),
        S_IS_DONE_VAK => Some(Some(i32::from(
            get_global(runner, GLOBAL_OND_DIP_Q) == Q_RESOLVED
                && get_global(runner, "506OND_End") == 2,
        ))),
        S_END_IS_LS => Some(Some(i32::from(get_global(runner, GLOBAL_OND_DIP_END) == END_LIGHT))),
        S_END_IS_NEU => Some(Some(i32::from(get_global(runner, GLOBAL_OND_DIP_END) == END_NEUTRAL))),
        S_END_IS_DS => Some(Some(i32::from(get_global(runner, GLOBAL_OND_DIP_END) == END_DARK))),
        S_HAS_RELAY => Some(Some(i32::from(
            (get_global(runner, GLOBAL_OND_DIP_CLUE) & CLUE_RELAY_DECRYPTED) != 0,
        ))),
        S_NO_RELAY => Some(Some(i32::from(
            (get_global(runner, GLOBAL_OND_DIP_CLUE) & CLUE_RELAY_DECRYPTED) == 0,
        ))),
        S_CHK_PERS => Some(Some(i32::from(speaker_skill_at_least(runner, SKILL_PERSUADE, 8)))),
        S_CHK_AWR => Some(Some(i32::from(speaker_skill_at_least(runner, SKILL_AWARENESS, 7)))),
        S_CHK_FPERS => Some(Some(i32::from(speaker_has_force_persuade(runner)))),
        S_CHK_COMP => Some(Some(i32::from(speaker_skill_at_least(runner, SKILL_COMPUTER_USE, 6)))),
        S_CAN_BRIBE => Some(Some(i32::from(pc_gold(runner) >= BRIBE_COST))),

        // --- Actions ---
        S_ACT_ACCEPT => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_OND_DIP_Q) == Q_UNTOUCHED {
                set_global(runner, GLOBAL_OND_DIP_Q, Q_ACCEPTED);
                advance_journal(runner, 10);
            }
            Some(None)
        }
        S_ACT_C_PEACE => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_OND_DIP_Q) < Q_CYPHER_FOUND {
                set_global(runner, GLOBAL_OND_DIP_Q, Q_CYPHER_FOUND);
                let clues = get_global(runner, GLOBAL_OND_DIP_CLUE) | CLUE_CYPHER_RECOVERED | CLUE_FORGED_ADDENDUM;
                set_global(runner, GLOBAL_OND_DIP_CLUE, clues);
                award_xp(runner, owner, XP_CLUE);
                advance_journal(runner, 30);
            }
            Some(None)
        }
        S_ACT_C_BRIBE => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_OND_DIP_Q) < Q_CYPHER_FOUND
                && adjust_pc_gold(runner, owner, -(BRIBE_COST as i32))
            {
                set_global(runner, GLOBAL_OND_DIP_Q, Q_CYPHER_FOUND);
                let clues = get_global(runner, GLOBAL_OND_DIP_CLUE) | CLUE_CYPHER_RECOVERED | CLUE_FORGED_ADDENDUM;
                set_global(runner, GLOBAL_OND_DIP_CLUE, clues);
                award_xp(runner, owner, XP_CLUE);
                advance_journal(runner, 30);
            }
            Some(None)
        }
        S_ACT_C_DARK => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_OND_DIP_Q) < Q_CYPHER_FOUND {
                set_global(runner, GLOBAL_OND_DIP_Q, Q_CYPHER_FOUND);
                let clues = get_global(runner, GLOBAL_OND_DIP_CLUE) | CLUE_CYPHER_RECOVERED | CLUE_FORGED_ADDENDUM;
                set_global(runner, GLOBAL_OND_DIP_CLUE, clues);
                shift_alignment(runner, owner, ALIGN_DARK, 4);
                award_xp(runner, owner, XP_CLUE);
                advance_journal(runner, 30);
            }
            Some(None)
        }
        S_ACT_C_FIGHT => {
            ensure_globals(runner);
            shift_alignment(runner, owner, ALIGN_DARK, 4);
            let target = find_creature_by_tag(runner, TAG_OND_COURIER).unwrap_or(owner);
            turn_creature_hostile(runner, target);
            Some(None)
        }
        S_ACT_R_COMP => {
            ensure_globals(runner);
            let prev = get_global(runner, GLOBAL_OND_DIP_CLUE);
            if (prev & CLUE_RELAY_DECRYPTED) == 0 {
                set_global(runner, GLOBAL_OND_DIP_CLUE, prev | CLUE_RELAY_DECRYPTED | CLUE_FORGED_ADDENDUM);
                award_xp(runner, owner, XP_CLUE);
                if get_global(runner, GLOBAL_OND_DIP_Q) == Q_ACCEPTED {
                    advance_journal(runner, 20);
                }
            }
            Some(None)
        }
        S_ACT_R_AWR => {
            ensure_globals(runner);
            let prev = get_global(runner, GLOBAL_OND_DIP_CLUE);
            if (prev & CLUE_RELAY_DECRYPTED) == 0 {
                set_global(runner, GLOBAL_OND_DIP_CLUE, prev | CLUE_RELAY_DECRYPTED);
                award_xp(runner, owner, XP_CLUE_MINOR);
                if get_global(runner, GLOBAL_OND_DIP_Q) == Q_ACCEPTED {
                    advance_journal(runner, 20);
                }
            }
            Some(None)
        }
        S_ACT_R_BASIC => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_OND_DIP_Q) == Q_ACCEPTED {
                advance_journal(runner, 20);
            }
            Some(None)
        }
        S_ACT_RES_LS => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_OND_DIP_Q) != Q_RESOLVED {
                set_global(runner, GLOBAL_OND_DIP_Q, Q_RESOLVED);
                set_global(runner, GLOBAL_OND_DIP_END, END_LIGHT);
                shift_alignment(runner, owner, ALIGN_LIGHT, 8);
                award_xp(runner, owner, XP_RESOLVE);
                let _ = adjust_pc_gold(runner, owner, CREDITS_LIGHT);
                give_party_item(runner, ITEM_REGAL_VISOR);
                adjust_kreia_influence(runner, -4);
                advance_journal(runner, 40);
            }
            Some(None)
        }
        S_ACT_RES_NEU => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_OND_DIP_Q) != Q_RESOLVED {
                set_global(runner, GLOBAL_OND_DIP_Q, Q_RESOLVED);
                set_global(runner, GLOBAL_OND_DIP_END, END_NEUTRAL);
                // Strictly zero alignment shift ("The Grey Path") + Kreia Influence via PR_KREIA_INF_ABS!
                award_xp(runner, owner, XP_RESOLVE);
                let _ = adjust_pc_gold(runner, owner, CREDITS_NEUTRAL);
                give_party_item(runner, ITEM_REGAL_VISOR);
                adjust_kreia_influence(runner, 6);
                advance_journal(runner, 50);
            }
            Some(None)
        }
        S_ACT_RES_DS => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_OND_DIP_Q) != Q_RESOLVED {
                set_global(runner, GLOBAL_OND_DIP_Q, Q_RESOLVED);
                set_global(runner, GLOBAL_OND_DIP_END, END_DARK);
                shift_alignment(runner, owner, ALIGN_DARK, 8);
                award_xp(runner, owner, XP_RESOLVE);
                let _ = adjust_pc_gold(runner, owner, CREDITS_DARK);
                adjust_kreia_influence(runner, -4);
                advance_journal(runner, 60);
            }
            Some(None)
        }
        S_ACT_EPI_MARK => {
            ensure_globals(runner);
            let cur = get_global(runner, GLOBAL_OND_DIP_CLUE);
            set_global(runner, GLOBAL_OND_DIP_CLUE, cur | CLUE_EPILOGUE_HEARD);
            Some(None)
        }
        _ => None,
    }
}

// --- Entity Spawners & Module Entry Hook ------------------------------------------------------------

pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_OND_DIP, build_onderon_diplomat_dlg());
    d.register_custom_dlg(DLG_OND_COURIER, build_vaklu_courier_dlg());
    d.register_custom_dlg(DLG_OND_RELAY, build_diplomatic_relay_dlg());
}

fn spawn_courier(runner: &mut Runner) -> bool {
    if find_creature_by_tag(runner, TAG_OND_COURIER).is_some() {
        return false;
    }
    let id = runner.server.ids.allocate(false);
    let mut c = tsl_world::Creature::new(id);
    c.object.tag = TAG_OND_COURIER.to_vec();
    c.object.set_position(CANTINA_COURIER_POS.map(f32::to_bits), false);
    c.object
        .set_orientation([CANTINA_COURIER_YAW.cos(), CANTINA_COURIER_YAW.sin(), 0.0].map(f32::to_bits));
    c.object.max_hp = 120;
    c.object.current_hp = 120;
    c.current_hit_points_read = 120;
    c.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, COURIER_DISPLAY_NAME.as_bytes().to_vec())],
        fetched: false,
    };
    c.stats.is_pc = 0;
    c.player_created = 0;
    c.party_member = 0;
    c.commandable = 1;
    c.stats.interruptable = 1;
    c.stats.race = 6; // Humanoid
    c.stats.gender = 0;
    c.stats.faction = FACTION_STANDARD_NEUTRAL;
    c.stats.good_evil = 35;
    c.stats.base_alignment = 35;
    c.appearance.appearance_type = APP_VAKLU_COURIER;
    c.stats.appearance_type = APP_VAKLU_COURIER;
    c.stats.head = 1;
    c.stats.duplicating_head = 0xff;
    c.stats.conversation = resref16(DLG_OND_COURIER);
    c.stats.challenge_rating = 0.0f32.to_bits();
    c.multiplier_set = 0;
    c.stats.natural_ac = 2;
    c.stats.abilities = [12, 14, 12, 13, 10, 12];
    c.stats.rules.ability_modifiers = [1, 2, 1, 1, 0, 1];
    c.stats.rules.class_count = 1;
    c.stats.rules.classes[0].class = 4; // Scoundrel
    c.stats.rules.classes[0].level = 8;
    for slot in &mut c.scripts {
        slot.clear();
    }
    // Creature script slot 7 = ScriptDialogue (`tsl_world::creature::SCRIPTS[7]`)
    c.scripts[7] = S_OBJ_COUR_TALK.as_bytes().to_vec();

    // Equip a standard blaster pistol (`SLOT_RIGHTWEAPON = 0x10`) if combat breaks out.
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

    runner.server.register_creature(c, None);
    let state = runner.server.state_mut(id.0);
    state.spawned = true;
    state.commandable = true;
    true
}

fn spawn_relay(runner: &mut Runner) -> bool {
    if find_placeable_by_tag(runner, TAG_OND_RELAY).is_some() {
        return false;
    }
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = TAG_OND_RELAY.to_vec();
    p.template = resref16("plc_commpanel");
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, b"Tampered Diplomatic Relay".to_vec())],
        fetched: false,
    };
    p.appearance = PLC_APP_COMM_PANEL;
    p.object.set_position(CZERKA_RELAY_POS.map(f32::to_bits), false);
    p.object
        .set_orientation([-CZERKA_RELAY_YAW.sin(), CZERKA_RELAY_YAW.cos(), 0.0].map(f32::to_bits));
    p.bearing = CZERKA_RELAY_YAW.to_bits();
    let angle = (tsl_world::object::yaw(p.object.orientation()) as f64 * crate::place::DEGREES) as f32;
    p.set_orientation(tsl_world::object::quaternion([0.0, 0.0, 1.0], angle));
    p.faction = FACTION_STANDARD_NEUTRAL;
    p.useable = 1;
    p.has_inventory = 0;
    p.is_static = 0;
    p.object.plot = 1;
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    p.conversation = resref16(DLG_OND_RELAY);
    for slot in &mut p.scripts {
        slot.clear();
    }
    // Placeable script slot 12 = OnUsed (`tsl_world::placeable::SCRIPTS[12]`)
    p.scripts[12] = S_OBJ_RELAY_USE.as_bytes().to_vec();
    runner.server.module.tags.add(&p.object.tag, id.0);
    runner.server.ai.add(id.0, 0);
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        let resman = &runner.server.resman;
        let read_file = |name: &str, ty: tsl_formats::ResType| resman.read(name, ty).ok().flatten();
        area.place_placeable(p, &runner.server.rules, &read_file);
    }
    true
}

/// Updates an existing `pr_ond_courier` in saved `207tel` games so his nameplate includes
/// `"(Vaklu Courier)"` and relocates him out of the legacy hidden back corner into the prominent
/// open Cantina lounge bay (while leaving already-hostile or defeated couriers untouched).
fn migrate_courier_in_place(runner: &mut Runner) {
    let Some(cid) = find_creature_by_tag(runner, TAG_OND_COURIER) else {
        return;
    };
    let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
    else {
        return;
    };
    let want_name = COURIER_DISPLAY_NAME.as_bytes();
    let cur_name = c.data.stats.first_name.strings.first().map(|(_, s)| s.as_slice());
    if cur_name != Some(want_name) {
        c.data.stats.first_name = tsl_world::loc::Loc {
            strref: u32::MAX,
            strings: vec![(0, want_name.to_vec())],
            fetched: false,
        };
    }
    let pos = c.data.object.position();
    let near_legacy = (pos[0] - LEGACY_CANTINA_COURIER_POS[0])
        .hypot(pos[1] - LEGACY_CANTINA_COURIER_POS[1])
        < 1.25;
    if near_legacy
        && c.data.stats.faction != FACTION_HOSTILE_1
        && (c.data.object.current_hit_points() as i32) > 0
    {
        c.data
            .object
            .set_position(CANTINA_COURIER_POS.map(f32::to_bits), false);
        c.data.object.set_orientation(
            [CANTINA_COURIER_YAW.cos(), CANTINA_COURIER_YAW.sin(), 0.0].map(f32::to_bits),
        );
    }
    // Guarantee pre-existing saved couriers remain talkable and commandable.
    c.data.stats.conversation = resref16(DLG_OND_COURIER);
    if c.data.scripts[7].is_empty() {
        c.data.scripts[7] = S_OBJ_COUR_TALK.as_bytes().to_vec();
    }
    c.data.commandable = 1;
    let state = runner.server.state_mut(cid);
    state.commandable = true;
}

/// Relocates an existing `pr_ond_relay` in saved `209tel` games out of the legacy central
/// hallway spot (`[6.00, -27.20]`) flush against the North foyer wall (`[5.80, -21.55]`).
fn migrate_relay_in_place(runner: &mut Runner) {
    let Some(pid) = find_placeable_by_tag(runner, TAG_OND_RELAY) else {
        return;
    };
    let Some(area) = runner.server.area.as_mut() else {
        return;
    };
    let Some(Thing::Placeable(p)) = area.objects.get_mut(&ObjectId(pid)) else {
        return;
    };
    let pos = p.object.position();
    let dx = pos[0] - LEGACY_CZERKA_RELAY_POS[0];
    let dy = pos[1] - LEGACY_CZERKA_RELAY_POS[1];
    if dx * dx + dy * dy < 1.5 * 1.5 {
        p.object.set_position(CZERKA_RELAY_POS.map(f32::to_bits), false);
        p.object
            .set_orientation([-CZERKA_RELAY_YAW.sin(), CZERKA_RELAY_YAW.cos(), 0.0].map(f32::to_bits));
        p.bearing = CZERKA_RELAY_YAW.to_bits();
        let angle = (tsl_world::object::yaw(p.object.orientation()) as f64 * crate::place::DEGREES) as f32;
        p.set_orientation(tsl_world::object::quaternion([0.0, 0.0, 1.0], angle));
    }
}

/// Ensures **"The Iziz Ecological Charter"** dialogues & investigation entities are wired cleanly
/// across `204tel` (`ond_dip`), `207tel` (`pr_ond_courier`), and `209tel` (`pr_ond_relay`).
///
/// 100% idempotent on fresh modules AND pre-existing saves; returns count of newly spawned entities.
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    reconcile_journal(runner);
    let module = active_module_lower(runner);
    if !matches!(module.as_str(), "204tel" | "207tel" | "209tel") {
        return 0;
    }
    register_dialogues(runner);
    let mut added = 0usize;
    match module.as_str() {
        "204tel" => {
            // Existing vanilla `ond_dip` already stands at (-70.37, 4.70, 0.0) with Conversation="ond_dip";
            // `register_dialogues` above transparently extends his conversation while preserving all 6 vanilla lines!
        }
        "207tel" => {
            crate::pazaak::reconcile_207tel_mebla_card(runner);
            crate::dialogue::rescue_trapped_207tel_gamorreans(runner);
            // Present in the Cantina until the Charter sidequest is resolved so both live playtesters
            // and visual QA can immediately find him standing cleanly unobstructed in the lounge alcove.
            if get_global(runner, GLOBAL_OND_DIP_Q) < Q_RESOLVED {
                if spawn_courier(runner) {
                    added += 1;
                } else {
                    migrate_courier_in_place(runner);
                }
            }
        }
        "209tel" => {
            if spawn_relay(runner) {
                added += 1;
            } else {
                migrate_relay_in_place(runner);
            }
        }
        _ => {}
    }
    added
}

// --- Clean-Room 3951 BBY Dialogues (Preserving ALL 6 Vanilla `ond_dip.dlg` Lines Verbatim!) ---------

/// Builds the extended `ond_dip` conversation:
/// - Entries `0..=5` & Replies `0..=4` preserve ALL 6 vanilla retail lines & `204ond_dip001..006`
///   voice-overs **verbatim**!
/// - Entries `6..=19` deliver **"The Iziz Ecological Charter"** hook, turn-in, 3 distinct moral
///   resolutions (Light, Neutral/Grey + Kreia Influence, Dark), and reactive post-Onderon epilogues!
pub fn build_onderon_diplomat_dlg() -> Dlg {
    let entries = vec![
        // E0: VANILLA VERBATIM (`strref 109267`, `204ond_dip004`)
        voiced_entry(
            "Hello there and greetings from Iziz and Onderon.",
            "204ond_dip004",
            "",
            vec![
                link(5, S_CAN_START),
                link(6, S_IS_ACTIVE),
                link(7, S_HAS_CYPHER),
                link(14, S_IS_DONE_TAL),
                link(16, S_IS_DONE_PRE),
                rlink(2),
                rlink(1),
                rlink(0),
            ],
        ),
        // E1: VANILLA VERBATIM (`strref 109268`, `204ond_dip006`)
        voiced_entry(
            "The Ithorians negotiated the export of flora and fauna from Onderon, but with their disagreements with Czerka, the status of our arrangement is in the air.",
            "204ond_dip006",
            "",
            vec![
                link(5, S_CAN_START),
                link(6, S_IS_ACTIVE),
                link(7, S_HAS_CYPHER),
                rlink(2),
                rlink(0),
            ],
        ),
        // E2: VANILLA VERBATIM (`strref 109269`, `204ond_dip005`)
        voiced_entry(
            "I am a diplomat from Queen Talia on Onderon. My stay was supposed to have been shorter, but the contract disputes over the restoration project have prolonged it.",
            "204ond_dip005",
            "",
            vec![
                link(5, S_CAN_START),
                link(6, S_IS_ACTIVE),
                link(7, S_HAS_CYPHER),
                rlink(1),
                rlink(0),
            ],
        ),
        // E3: VANILLA VERBATIM (`strref 109270`, `204ond_dip001`, active when `506OND_End == 2`)
        voiced_entry(
            "Hello there. I'm sorry but I must be brief, General Vaklu has ordered the immediate return of all members of the diplomatic corps.",
            "204ond_dip001",
            "",
            vec![link(15, S_IS_DONE_VAK), rlink(3), rlink(0)],
        ),
        // E4: VANILLA VERBATIM (`strref 109271`, `204ond_dip002`)
        voiced_entry(
            "General Vaklu did not agree with the policies of Queen Talia in regards to our alliances and relationship with the Republic.",
            "204ond_dip002",
            "",
            vec![rlink(4)],
        ),
        // E5: VANILLA VERBATIM (`strref 109272`, `204ond_dip003`)
        voiced_entry(
            "He favors a more isolationist approach, and thus I, along with others like me, have been recalled to Iziz.",
            "204ond_dip003",
            "",
            vec![link(15, S_IS_DONE_VAK), rlink(0)],
        ),
        // E6: Quest Hook -- Envoy Loran Valis confides the forged Charter & stolen Royal Signet Cypher
        voiced_entry(
            "Lower your voice, please. I am Envoy Loran Valis, and my delegation has been compromised. Last cycle someone intercepted my encrypted courier pouch, stole Queen Talia's Royal Signet Cypher, and slipped General Vaklu's separatist tariff riders and Czerka exclusivity clauses into the Iziz-Ithorian Ecological Charter.",
            "pr_ond_vo_dip01",
            "",
            vec![rlink(8), rlink(9), rlink(0)],
        ),
        // E7: Quest Acceptance Details
        voiced_entry(
            "If that forged addendum transmits to Coruscant under Queen Talia's seal, the Republic Senate will freeze Telos's Onderon bioshipments and blame the Crown. A covert Vaklu courier named Daro Krell was spotted inside the Citadel Station Cantina -- and my aides noticed an unauthorized splice on a diplomatic relay inside the Czerka Offices foyer. Recover the Royal Signet Cypher before it is too late.",
            "pr_ond_vo_dip02",
            S_ACT_ACCEPT,
            vec![rlink(0)],
        ),
        // E8: Active Quest Reminder
        voiced_entry(
            "Time is short, friend. Track down General Vaklu's courier Daro Krell inside the Citadel Station Cantina and recover Queen Talia's Royal Signet Cypher. If you need leverage on Czerka's involvement, check the tampered diplomatic relay inside the Czerka Offices foyer.",
            "pr_ond_vo_dip03",
            "",
            vec![rlink(0)],
        ),
        // E9: Turn-In Opening (offers Light Side, Neutral/Grey Path, and Dark Side resolutions!)
        voiced_entry(
            "You actually recovered the Royal Signet Cypher -- and proof of Czerka's hand in Vaklu's forged tariff riders! The Senate courier packet leaves this cycle. How do you advise I handle this before Czerka spins the scandal against Iziz?",
            "pr_ond_vo_dip04",
            "",
            vec![rlink(10), rlink(11), rlink(12), rlink(13)],
        ),
        // E10: Resolution 1 -- Light Side (Restore Queen Talia's Authentic Charter)
        voiced_entry(
            "You are right. Light and transparency are the only shield against Vaklu's whispers. I will re-seal Queen Talia's authentic Ecological Charter, submit Czerka's tampering logs directly to the Ithorians and the Republic Senate, and ensure Telos's restoration shipments fly unimpeded. Please accept these credits and an Iziz court Regal Visor with Queen Talia's gratitude.",
            "pr_ond_vo_dip05",
            S_ACT_RES_LS,
            vec![rlink(0)],
        ),
        // E11: Resolution 2 -- Neutral / Pragmatic ("The Grey Path" + Kreia Influence!)
        voiced_entry(
            "A masterstroke of court craft. Instead of giving Vaklu and Czerka a noisy Senate spectacle, I will counter-amend their forged riders into strict Republic oversight clauses and lock Czerka's own collusion ledger inside the audit escrow. Neither side dares challenge the Charter now -- and Telos still receives its flora. Take this stipend and my ceremonial Regal Visor; you think like an Iziz chancellor.",
            "pr_ond_vo_dip06",
            S_ACT_RES_NEU,
            vec![rlink(0)],
        ),
        // E12: Resolution 3 -- Dark Side (Extort Envoy Valis / Broker the Forged Charter)
        voiced_entry(
            "So you are no better than Czerka's vultures... Fine. Take the entire diplomatic contingency fund -- twelve hundred credits -- and keep your silence while I salvage whatever scraps remain of Iziz's standing. Leave my sight.",
            "pr_ond_vo_dip07",
            S_ACT_RES_DS,
            vec![rlink(0)],
        ),
        // E13: Post-Onderon Epilogue (Queen Talia Won + Light Side Charter)
        voiced_entry(
            "Queen Talia's victory in Iziz has vindicated every risk we took! Because you exposed Vaklu and Czerka's forgery in open Senate record, the Republic approved double ecological transports from Onderon to the Ithorian restoration zones. You saved both worlds a great deal of grief.",
            "pr_ond_vo_dip08",
            S_ACT_EPI_MARK,
            vec![rlink(0)],
        ),
        // E14: Post-Onderon Epilogue (Queen Talia Won + Neutral/Grey Charter)
        voiced_entry(
            "With Queen Talia firmly on the throne, our quiet counter-amendment proved priceless. Czerka's directors found themselves bound by their own forged audit clauses without a single line of scandal touching the Crown. Onderon's beasts and forests are already reaching Telos's surface.",
            "pr_ond_vo_dip09",
            S_ACT_EPI_MARK,
            vec![rlink(0)],
        ),
        // E15: Post-Onderon Epilogue (Queen Talia Won + Dark Side Extortion)
        voiced_entry(
            "Queen Talia held Iziz without your honor, offworlder. Her ministers had to pay twice over to unwind the compromised riders you profited from, and Czerka stalled two full restoration convoys. Enjoy your credits -- Iziz has a long memory.",
            "pr_ond_vo_dip10",
            S_ACT_EPI_MARK,
            vec![rlink(0)],
        ),
        // E16: Post-Onderon Epilogue (General Vaklu Won + Light Side Charter)
        voiced_entry(
            "General Vaklu's officers ordered every Republic contract torn up -- yet because you filed Queen Talia's authentic Ecological Charter cleanly into Republic Senate escrow, the Ithorians still hold legal claim to the seed-banks already in orbit. Your honesty bought Telos precious time.",
            "pr_ond_vo_dip11",
            S_ACT_EPI_MARK,
            vec![rlink(0)],
        ),
        // E17: Post-Onderon Epilogue (General Vaklu Won + Neutral/Grey Charter)
        voiced_entry(
            "Even Vaklu's separatist auditors could not break the counter-amended escrow you helped me draft. Czerka cannot seize the shipments without implicating Vaklu's own agents, so the restoration stock remains safely in Ithorian hands while I am recalled to Iziz. Shrewd work.",
            "pr_ond_vo_dip12",
            S_ACT_EPI_MARK,
            vec![rlink(0)],
        ),
        // E18: Post-Onderon Epilogue (General Vaklu Won + Dark Side Extortion)
        voiced_entry(
            "General Vaklu's regime wasted no time exploiting the compromised charter clauses you bled me over. Czerka walked away with the export rights and the Ithorians were left empty-handed. I suppose you got everything you wanted out of it.",
            "pr_ond_vo_dip13",
            S_ACT_EPI_MARK,
            vec![rlink(0)],
        ),
        // E19: Post-Resolution (Pre-Onderon) Brief Follow-Up
        voiced_entry(
            "The Ecological Charter packet has already cleared the Coruscant relay. Once matters on Onderon settle between Queen Talia and General Vaklu, we will see how well our work endures.",
            "pr_ond_vo_dip14",
            "",
            vec![rlink(0)],
        ),
    ];

    let replies = vec![
        // R0: VANILLA VERBATIM (`strref 109273`)
        reply_node("I'll be going now.", "", vec![]),
        // R1: VANILLA VERBATIM (`strref 109274`)
        reply_node("Why are you here?", "", vec![rlink(1)]),
        // R2: VANILLA VERBATIM (`strref 109275`)
        reply_node("Who are you?", "", vec![rlink(2)]),
        // R3: VANILLA VERBATIM (`strref 109276`)
        reply_node("Why is that?", "", vec![rlink(4)]),
        // R4: VANILLA VERBATIM (empty continue node to E5)
        reply_node("", "", vec![rlink(5)]),
        // R5: Quest Hook Reply -> E6
        reply_node(
            "You look unusually tense for a routine envoy. Is something more than contract disputes troubling your delegation?",
            "",
            vec![rlink(6)],
        ),
        // R6: Active Reminder Reply -> E8
        reply_node("About the Iziz Ecological Charter -- remind me what leads we have.", "", vec![rlink(8)]),
        // R7: Turn-In Reply -> E9
        reply_node(
            "I recovered your Royal Signet Cypher and uncovered who tampered with the Iziz Charter.",
            "",
            vec![rlink(9)],
        ),
        // R8: Accept Quest -> E7
        reply_node(
            "Tell me where to look. I will recover your Royal Signet Cypher and find the saboteur.",
            "",
            vec![rlink(7)],
        ),
        // R9: Accept Pragmatically -> E7
        reply_node(
            "Political sabotage on Citadel Station interests me. Give me the leads and we will see what turns up.",
            "",
            vec![rlink(7)],
        ),
        // R10: Light Side Resolution -> E10
        reply_node(
            "[Light Side] Restore Queen Talia's authentic Charter and expose Czerka and Vaklu's tampering to the Senate and Ithorians.",
            "",
            vec![rlink(10)],
        ),
        // R11: Neutral / Pragmatic ("The Grey Path") Resolution -> E11
        reply_node(
            "[Neutral / Pragmatic] Quietly counter-amend the forged riders and lock Czerka's blackmail ledger into the audit escrow -- preserve the shipments without giving Vaklu a public scandal.",
            "",
            vec![rlink(11)],
        ),
        // R12: Dark Side Resolution -> E12
        reply_node(
            "[Dark Side] Hand over your entire contingency fund -- or I sell this Royal Signet Cypher and Vaklu's forged riders straight to Czerka.",
            "",
            vec![rlink(12)],
        ),
        // R13: Hold decision
        reply_node("Give me a moment to think over how to play this.", "", vec![]),
        // R14: Post-Onderon Talia Epilogue -> branches by resolution ending
        reply_node(
            "Word reached Citadel Station that Queen Talia holds Iziz. How did the Ecological Charter fare?",
            "",
            vec![link(13, S_END_IS_LS), link(14, S_END_IS_NEU), rlink(15)],
        ),
        // R15: Post-Onderon Vaklu Epilogue -> branches by resolution ending
        reply_node(
            "Before you return to Iziz -- what became of the Ecological Charter we settled?",
            "",
            vec![link(16, S_END_IS_LS), link(17, S_END_IS_NEU), rlink(18)],
        ),
        // R16: Post-Resolution Pre-Onderon status check -> E19
        reply_node("How is the Iziz Ecological Charter holding up?", "", vec![rlink(19)]),
    ];

    wrap_dlg(vec![link(3, S_VAKLU_WIN), rlink(0)], entries, replies)
}

/// Builds the covert Vaklu Separatist Courier (`pr_ond_courier`, *Daro Krell*) dialogue in `207tel` Cantina.
pub fn build_vaklu_courier_dlg() -> Dlg {
    let entries = vec![
        // E0: Active quest confrontation (`PR_OND_DIP_Q == 1`)
        voiced_entry(
            "Watch where you lean, offworlder. I am just an Onderon merchant having a quiet drink -- I don't know anything about any Iziz envoy or missing diplomatic pouches.",
            "pr_ond_vo_cur01",
            "",
            vec![
                link(0, S_HAS_RELAY),
                link(1, S_CHK_PERS),
                link(2, S_CHK_AWR),
                link(3, S_CHK_FPERS),
                link(4, S_CAN_BRIBE),
                rlink(5),
                rlink(6),
                rlink(7),
            ],
        ),
        // E1: Pre-quest brush-off (`PR_OND_DIP_Q == 0`) -- 2 replies so clicking him opens a proper
        // cinematic exchange rather than firing an instant silent one-liner bark!
        voiced_entry(
            "Keep moving, spacer. Citadel Station has enough busybodies without you staring at every Onderon traveler in the Cantina.",
            "pr_ond_vo_cur02",
            "",
            vec![rlink(8), rlink(7)],
        ),
        // E2: Post-recovery line (`PR_OND_DIP_Q >= 2`)
        voiced_entry(
            "You already have Queen Talia's Royal Signet Cypher and the forged draft. Take them back to Valis and leave me off Czerka's ledger.",
            "pr_ond_vo_cur03",
            "",
            vec![rlink(7)],
        ),
        // E3: Peaceful / Skill / Relay Leverage / Force Persuade Surrender
        voiced_entry(
            "Blast it -- alright, keep your voice down! Czerka promised Vaklu's handler clean clearance if we slipped their exclusivity riders into the Charter, and I figured they'd hang me out to dry the moment the Senate audited it. Here: Queen Talia's Royal Signet Cypher and the forged draft. I'm catching the next freighter off Citadel Station.",
            "pr_ond_vo_cur04",
            S_ACT_C_PEACE,
            vec![rlink(7)],
        ),
        // E4: Bribe Surrender (`150 cr`)
        voiced_entry(
            "One hundred and fifty Republic credits beats whatever Czerka was going to stiff me for. Take the Royal Signet Cypher and Vaklu's tariff addendum -- you never saw me in this Cantina.",
            "pr_ond_vo_cur05",
            S_ACT_C_BRIBE,
            vec![rlink(7)],
        ),
        // E5: Dark Side Intimidation Surrender (`+4 DS`)
        voiced_entry(
            "Easy -- don't draw a weapon in the Cantina! Take the blasted Royal Signet Cypher and the forged Czerka riders! General Vaklu isn't paying me enough to die on Telos!",
            "pr_ond_vo_cur06",
            S_ACT_C_DARK,
            vec![rlink(7)],
        ),
        // E6: Provoke Fight (`turn_creature_hostile`; killing him recovers Cypher cleanly!)
        voiced_entry(
            "You want Queen Talia's seal? Try pulling it off my corpse, Republic lapdog!",
            "pr_ond_vo_cur07",
            S_ACT_C_FIGHT,
            vec![rlink(7)],
        ),
        // E7: Pre-quest deflection follow-up
        voiced_entry(
            "Never heard of him. Take your questions back to the Residential module -- I have a freighter to catch.",
            "pr_ond_vo_cur08",
            "",
            vec![rlink(7)],
        ),
    ];

    let replies = vec![
        // R0: Relay Evidence Leverage (auto-pass if 209tel relay decrypted!)
        reply_node(
            "[Decrypted Relay Logs] I sliced Czerka's relay in their offices -- they already logged you as an expendable Vaklu patsy. Hand over the Royal Signet Cypher before they silence you.",
            "",
            vec![rlink(3)],
        ),
        // R1: [Persuade]
        reply_node(
            "[Persuade] Think it through: once the Senate flags forged Vaklu riders, Czerka burns the courier first. Give me the Royal Signet Cypher and walk away alive.",
            "",
            vec![rlink(3)],
        ),
        // R2: [Awareness]
        reply_node(
            "[Awareness] Iziz crimson signet wax on your datapad sleeve and a Czerka bearer-chit in your pocket. Drop the merchant act and hand over Queen Talia's cypher.",
            "",
            vec![rlink(3)],
        ),
        // R3: [Force Persuade]
        reply_node(
            "[Force Persuade] You do not want Czerka's blood on your hands. Give me the Royal Signet Cypher and forget we spoke.",
            "",
            vec![rlink(3)],
        ),
        // R4: [Bribe - 150 Credits]
        reply_node(
            "[150 Credits] Save us both the trouble. Take 150 credits and hand over Queen Talia's cypher and the forged addendum.",
            "",
            vec![rlink(4)],
        ),
        // R5: [Dark Side / Threaten]
        reply_node(
            "[Dark Side] Hand over the Royal Signet Cypher right now, or I leave pieces of you across this Cantina floor.",
            "",
            vec![rlink(5)],
        ),
        // R6: [Dark Side / Attack]
        reply_node(
            "[Attack] Enough talk. I'll take the cypher off your body.",
            "",
            vec![rlink(6)],
        ),
        // R7: Leave
        reply_node("[Step back]", "", vec![]),
        // R8: Pre-quest probe
        reply_node("Are you waiting on someone from Queen Talia's delegation?", "", vec![rlink(7)]),
    ];

    wrap_dlg(
        vec![link(0, S_IS_ACTIVE), link(2, S_HAS_CYPHER), rlink(1)],
        entries,
        replies,
    )
}

/// Builds the optional Tampered Diplomatic Relay (`pr_ond_relay`) console dialogue in `209tel` Czerka Offices.
pub fn build_diplomatic_relay_dlg() -> Dlg {
    let entries = vec![
        // E0: Active quest inspection (`PR_OND_DIP_Q == 1` or `2`, relay not yet decrypted)
        voiced_entry(
            "An unauthorized burst-transceiver splice has been wired into this Czerka foyer comm panel, intercepting outbound Iziz diplomatic packets bound for Coruscant.",
            "",
            "",
            vec![link(0, S_CHK_COMP), link(1, S_CHK_AWR), rlink(2), rlink(3)],
        ),
        // E1: Pre-quest inspection (`PR_OND_DIP_Q == 0`) -- 2 replies so using the console opens a
        // full readable dialogue instead of firing an instant one-liner bark!
        voiced_entry(
            "The terminal carries an encrypted diplomatic relay buffer marked with an Iziz royal routing header. Without context from the Onderon delegation, tampering with it would serve no purpose.",
            "",
            "",
            vec![rlink(4), rlink(3)],
        ),
        // E2: Already decrypted (`CLUE_RELAY_DECRYPTED` set)
        voiced_entry(
            "The decrypted Czerka-Vaklu routing logs are already copied to your datapad: Czerka liaisons inserted exclusivity clauses alongside General Vaklu's tariff riders and flagged their Cantina courier as expendable.",
            "",
            "",
            vec![rlink(3)],
        ),
        // E3: [Computer Use] Full decryption success
        voiced_entry(
            "Decryption complete. You extract the unredacted collusion log: a Czerka liaison coordinated with Vaklu courier Daro Krell in the Citadel Cantina to splice tariff riders and Czerka export exclusivity into the Iziz Ecological Charter -- and tagged Krell for termination once the packet clears.",
            "",
            S_ACT_R_COMP,
            vec![rlink(3)],
        ),
        // E4: [Awareness] Routing trace success
        voiced_entry(
            "Following the physical splice and unshielded handshake bursts, you isolate the burst-relay's local receiving node inside the Citadel Station Cantina and copy the Czerka authorization timestamp.",
            "",
            S_ACT_R_AWR,
            vec![rlink(3)],
        ),
        // E5: Basic header trace (zero-skill fallback)
        voiced_entry(
            "Even without breaking the cipher, the relay's outbound ping log shows repeated short-range handshakes routed straight to a terminal in the Citadel Station Cantina.",
            "",
            S_ACT_R_BASIC,
            vec![rlink(3)],
        ),
        // E6: Pre-quest routing header diagnostic
        voiced_entry(
            "Header readout: IZIZ-ROYAL-CHARTER // TRANSIT BUFFER LOCKED. Origin tag points to Residential 082 West, outside the Ithorian Compound.",
            "",
            "",
            vec![rlink(3)],
        ),
    ];

    let replies = vec![
        // R0: [Computer Use]
        reply_node(
            "[Computer Use] Decrypt the Czerka-Vaklu diplomatic splice and copy the collusion logs without tripping alarms.",
            "",
            vec![rlink(3)],
        ),
        // R1: [Awareness]
        reply_node(
            "[Awareness] Inspect the physical splice and isolate the burst-relay's local handshake destination.",
            "",
            vec![rlink(4)],
        ),
        // R2: Basic fallback
        reply_node("[Trace the unencrypted routing header]", "", vec![rlink(5)]),
        // R3: Log off
        reply_node("[Log out]", "", vec![]),
        // R4: Pre-quest header check
        reply_node("[Check routing header metadata]", "", vec![rlink(6)]),
    ];

    wrap_dlg(
        vec![
            link(2, S_HAS_RELAY),
            link(0, S_IS_ACTIVE),
            link(0, S_HAS_CYPHER),
            rlink(1),
        ],
        entries,
        replies,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::Server;
    use tsl_dialogue::model::res_text;
    use tsl_nwscript::nss::Definitions;

    fn make_runner(module_name: &str, gold: u32, comp: i8, awr: i8, pers: i8, has_force_pers: bool) -> Runner {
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
        pc.object.max_hp = 100;
        pc.object.current_hp = 100;
        pc.current_hit_points_read = 100;
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.commandable = 1;
        pc.stats.good_evil = 50;
        pc.gold = gold;
        pc.stats.abilities = [12, 12, 12, 12, 12, 12];
        pc.stats.rules.skill_ranks = vec![comp, 0, 0, awr, pers, 0, 0, 0];
        pc.stats.rules.class_count = 1;
        pc.stats.rules.classes[0].class = 1;
        pc.stats.rules.classes[0].level = 8;
        if has_force_pers {
            pc.stats.rules.classes[0].known[0].push(SPELL_AFFECT_MIND);
        }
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
        server.party.client_slots.push(pc_id.0);
        server.party.controlled = Some(pc_id.0);
        server.party.table = Some(tsl_formats::save::PartyTable {
            pc_name: String::new(),
            credits: i64::from(gold),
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
        Runner::new(server, Definitions::parse("").unwrap())
    }

    #[test]
    fn onderon_diplomat_preserves_all_six_vanilla_lines_and_script_lengths() {
        let dlg = build_onderon_diplomat_dlg();
        assert!(dlg.ok && dlg.stage == Stage::Done);
        let expected_vanilla = [
            ("Hello there and greetings from Iziz and Onderon.", "204ond_dip004"),
            ("The Ithorians negotiated the export of flora and fauna from Onderon, but with their disagreements with Czerka, the status of our arrangement is in the air.", "204ond_dip006"),
            ("I am a diplomat from Queen Talia on Onderon. My stay was supposed to have been shorter, but the contract disputes over the restoration project have prolonged it.", "204ond_dip005"),
            ("Hello there. I'm sorry but I must be brief, General Vaklu has ordered the immediate return of all members of the diplomatic corps.", "204ond_dip001"),
            ("General Vaklu did not agree with the policies of Queen Talia in regards to our alliances and relationship with the Republic.", "204ond_dip002"),
            ("He favors a more isolationist approach, and thus I, along with others like me, have been recalled to Iziz.", "204ond_dip003"),
        ];
        for (i, (want_txt, want_vo)) in expected_vanilla.iter().enumerate() {
            let txt = String::from_utf8_lossy(&dlg.entries[i].text.as_ref().unwrap().strings[0].1);
            assert_eq!(txt.as_ref(), *want_txt, "vanilla E{i} text mismatch");
            assert_eq!(res_text(&dlg.entries[i].sound), *want_vo, "vanilla E{i} VO mismatch");
        }
        for (name, d) in [
            ("ond_dip", build_onderon_diplomat_dlg()),
            ("pr_ond_cour", build_vaklu_courier_dlg()),
            ("pr_ond_relay", build_diplomatic_relay_dlg()),
        ] {
            for (i, e) in d.entries.iter().enumerate() {
                let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} E{i} non-ASCII: {txt}");
            }
            for (i, r) in d.replies.iter().enumerate() {
                let txt = String::from_utf8_lossy(&r.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} R{i} non-ASCII: {txt}");
            }
        }
        for g in [GLOBAL_OND_DIP_Q, GLOBAL_OND_DIP_CLUE, GLOBAL_OND_DIP_END] {
            assert!(g.len() <= 21, "global {g} exceeds 21 bytes");
        }
        for s in [
            S_OBJ_COUR_TALK, S_OBJ_RELAY_USE, S_VAKLU_WIN, S_TALIA_WIN, S_CAN_START, S_IS_ACTIVE,
            S_HAS_CYPHER, S_IS_DONE_PRE, S_IS_DONE_TAL, S_IS_DONE_VAK, S_END_IS_LS, S_END_IS_NEU,
            S_END_IS_DS, S_HAS_RELAY, S_NO_RELAY, S_CHK_PERS, S_CHK_AWR, S_CHK_FPERS, S_CHK_COMP,
            S_CAN_BRIBE, S_ACT_ACCEPT, S_ACT_C_PEACE, S_ACT_C_BRIBE, S_ACT_C_DARK, S_ACT_C_FIGHT,
            S_ACT_R_COMP, S_ACT_R_AWR, S_ACT_R_BASIC, S_ACT_RES_LS, S_ACT_RES_NEU, S_ACT_RES_DS,
            S_ACT_EPI_MARK,
        ] {
            assert!(s.len() <= 16, "script {s} exceeds 16-byte CResRef limit");
        }
    }

    #[test]
    fn onderon_diplomat_all_three_resolutions_skills_kreia_influence_and_epilogues() {
        // 1. Light Side path: Computer Use on 209tel relay -> Persuade courier in 207tel -> Light Side turn-in.
        {
            let mut r = make_runner("204tel", 400, 8, 8, 10, true);
            assert_eq!(ensure_module_hooks(&mut r), 0);
            assert_eq!(run_custom_dialogue_script(&mut r, S_CAN_START, 0), Some(Some(1)));
            assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_COMP, 0), Some(Some(1)));
            assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_PERS, 0), Some(Some(1)));
            assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_AWR, 0), Some(Some(1)));
            assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_FPERS, 0), Some(Some(1)));

            run_custom_dialogue_script(&mut r, S_ACT_ACCEPT, 0);
            assert_eq!(get_global(&r, GLOBAL_OND_DIP_Q), Q_ACCEPTED);
            assert!(custom_journal_entry(JRL_OND_DIP, 10).is_some_and(|(t, _, done, p)| t == "The Iziz Ecological Charter" && !done && p == PLANET_TELOS));

            // 209tel optional relay decrypt (Computer Use)
            r.server.module.name = "209tel".into();
            assert_eq!(ensure_module_hooks(&mut r), 1);
            assert_eq!(ensure_module_hooks(&mut r), 0, "idempotent relay spawn");
            run_custom_dialogue_script(&mut r, S_ACT_R_COMP, 0);
            assert_eq!(run_custom_dialogue_script(&mut r, S_HAS_RELAY, 0), Some(Some(1)));

            // 207tel courier surrender via Persuade / Relay logs
            r.server.module.name = "207tel".into();
            assert_eq!(ensure_module_hooks(&mut r), 1);
            assert_eq!(ensure_module_hooks(&mut r), 0, "idempotent courier spawn");
            run_custom_dialogue_script(&mut r, S_ACT_C_PEACE, 0);
            assert_eq!(get_global(&r, GLOBAL_OND_DIP_Q), Q_CYPHER_FOUND);
            assert_eq!(run_custom_dialogue_script(&mut r, S_HAS_CYPHER, 0), Some(Some(1)));

            // Light Side turn-in at 204tel
            let pc = crate::disturbances::exile_pc(&r).unwrap();
            let align0 = r.creature_of(pc).unwrap().data.stats.good_evil;
            let gold0 = pc_gold(&r);
            run_custom_dialogue_script(&mut r, S_ACT_RES_LS, 0);
            assert_eq!(get_global(&r, GLOBAL_OND_DIP_Q), Q_RESOLVED);
            assert_eq!(get_global(&r, GLOBAL_OND_DIP_END), END_LIGHT);
            assert!(r.creature_of(pc).unwrap().data.stats.good_evil > align0);
            assert_eq!(pc_gold(&r), gold0 + CREDITS_LIGHT as u32);
            assert!(r.server.party.items.iter().any(|it| it.object.tag.eq_ignore_ascii_case(ITEM_REGAL_VISOR.as_bytes())));
            assert_eq!(get_global(&r, crate::party_world::GLOBAL_KREIA_INF_ABS), 4);
            assert!(custom_journal_entry(JRL_OND_DIP, 40).is_some_and(|(_, _, done, _)| done));

            // Post-Onderon Queen Talia epilogue (`506OND_End == 1`)
            set_global(&mut r, "506OND_End", 1);
            assert_eq!(run_custom_dialogue_script(&mut r, S_IS_DONE_TAL, 0), Some(Some(1)));
            assert_eq!(run_custom_dialogue_script(&mut r, S_END_IS_LS, 0), Some(Some(1)));
            run_custom_dialogue_script(&mut r, S_ACT_EPI_MARK, 0);
            assert_ne!(get_global(&r, GLOBAL_OND_DIP_CLUE) & CLUE_EPILOGUE_HEARD, 0);
        }

        // 2. Neutral / Pragmatic ("The Grey Path"): zero alignment shift + +6 Kreia Influence via PR_KREIA_INF_ABS!
        {
            let mut r = make_runner("204tel", 300, 2, 2, 2, false);
            assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_COMP, 0), Some(Some(0)));
            assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_FPERS, 0), Some(Some(0)));
            run_custom_dialogue_script(&mut r, S_ACT_ACCEPT, 0);
            // Bribe fallback works even with zero skills!
            assert_eq!(run_custom_dialogue_script(&mut r, S_CAN_BRIBE, 0), Some(Some(1)));
            run_custom_dialogue_script(&mut r, S_ACT_C_BRIBE, 0);
            assert_eq!(pc_gold(&r), 150);
            assert_eq!(get_global(&r, GLOBAL_OND_DIP_Q), Q_CYPHER_FOUND);

            let pc = crate::disturbances::exile_pc(&r).unwrap();
            let align0 = r.creature_of(pc).unwrap().data.stats.good_evil;
            run_custom_dialogue_script(&mut r, S_ACT_RES_NEU, 0);
            assert_eq!(get_global(&r, GLOBAL_OND_DIP_END), END_NEUTRAL);
            assert_eq!(r.creature_of(pc).unwrap().data.stats.good_evil, align0, "Grey Path must keep exact neutral alignment");
            assert_eq!(pc_gold(&r), 150 + CREDITS_NEUTRAL as u32);
            assert_eq!(r.server.party.table.as_ref().unwrap().influence[6], 56);
            assert_eq!(get_global(&r, crate::party_world::GLOBAL_KREIA_INF_ABS), 6);
            assert_eq!(crate::party_world::get_influence_value(&r, crate::party_world::NPC_KREIA), 56);

            // Post-Onderon General Vaklu epilogue (`506OND_End == 2`)
            set_global(&mut r, "506OND_End", 2);
            assert_eq!(run_custom_dialogue_script(&mut r, S_VAKLU_WIN, 0), Some(Some(1)));
            assert_eq!(run_custom_dialogue_script(&mut r, S_IS_DONE_VAK, 0), Some(Some(1)));
            assert_eq!(run_custom_dialogue_script(&mut r, S_END_IS_NEU, 0), Some(Some(1)));
        }

        // 3. Dark Side path + combat defeat fallback recovery!
        {
            let mut r = make_runner("207tel", 100, 0, 0, 0, false);
            assert_eq!(ensure_module_hooks(&mut r), 1);
            let courier = find_creature_by_tag(&r, TAG_OND_COURIER).expect("courier spawned in 207tel");
            run_custom_dialogue_script(&mut r, S_ACT_ACCEPT, 0);
            run_custom_dialogue_script(&mut r, S_ACT_C_FIGHT, courier);
            assert_eq!(r.creature_of(courier).unwrap().data.stats.faction, FACTION_HOSTILE_1);
            on_creature_defeated(&mut r, courier);
            assert_eq!(get_global(&r, GLOBAL_OND_DIP_Q), Q_CYPHER_FOUND);

            let pc = crate::disturbances::exile_pc(&r).unwrap();
            let align_before_ds = r.creature_of(pc).unwrap().data.stats.good_evil;
            let gold0 = pc_gold(&r);
            run_custom_dialogue_script(&mut r, S_ACT_RES_DS, 0);
            assert_eq!(get_global(&r, GLOBAL_OND_DIP_END), END_DARK);
            assert!(r.creature_of(pc).unwrap().data.stats.good_evil < align_before_ds);
            assert_eq!(pc_gold(&r), gold0 + CREDITS_DARK as u32);
            assert_eq!(get_global(&r, crate::party_world::GLOBAL_KREIA_INF_ABS), 4);
        }
    }

    #[test]
    fn live_207tel_and_209tel_spawns_sit_grounded_on_real_walkmeshes() {
        let game = [
            std::env::var_os("REDEMPTION_GAME_DIR").map(std::path::PathBuf::from),
            std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from),
            Some(std::path::PathBuf::from(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II")),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").exists());
        let Some(game) = game else { return };
        let defs = crate::script::definitions(&game).expect("nwscript defs");

        // 207tel Cantina courier grounded check
        {
            let server = Server::load_module(&game, "207tel").expect("load 207tel");
            let mut r = Runner::new(server, defs.clone());
            assert_eq!(ensure_module_hooks(&mut r), 1);
            let cid = find_creature_by_tag(&r, TAG_OND_COURIER).expect("courier in 207tel");
            let pos = r.creature_of(cid).unwrap().data.object.position();
            let area = r.server.area.as_ref().unwrap();
            let pt = [pos[0], pos[1], pos[2] + 0.3];
            assert!(area.walkmesh.position_walkable(pt).unwrap_or(false), "207tel courier must be walkable");
            let (wz, _) = area.walkmesh.compute_height(pt, true, None).expect("walkable 207tel courier");
            assert!((pos[2] - wz).abs() < 0.05, "207tel courier z={} vs wok={wz}", pos[2]);
        }

        // 209tel Czerka relay grounded check
        {
            let server = Server::load_module(&game, "209tel").expect("load 209tel");
            let mut r = Runner::new(server, defs);
            assert_eq!(ensure_module_hooks(&mut r), 1);
            let pid = find_placeable_by_tag(&r, TAG_OND_RELAY).expect("relay in 209tel");
            let area = r.server.area.as_ref().unwrap();
            let pos = area.get(ObjectId(pid)).unwrap().object().position();
            let pt = [pos[0], pos[1], pos[2] + 0.3];
            assert!(area.walkmesh.position_walkable(pt).unwrap_or(false), "209tel relay must be walkable");
            let (wz, _) = area.walkmesh.compute_height(pt, true, None).expect("walkable 209tel relay");
            assert!((pos[2] - wz).abs() < 0.05, "209tel relay z={} vs wok={wz}", pos[2]);
        }
    }

    #[test]
    fn live_global_jrl_custom_quest_advances_persists_across_load_and_heals_stuck_save() {
        let game = [
            std::env::var_os("REDEMPTION_GAME_DIR").map(std::path::PathBuf::from),
            std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from),
            Some(std::path::PathBuf::from(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II")),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").exists());
        let Some(game) = game else { return };
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        let mut server = Server::load_module(&game, "204tel").expect("load 204tel");
        assert!(
            server.resman.read("global", crate::journal::JRL).ok().flatten().is_some(),
            "retail global.jrl must be loaded to exercise the real no_category custom-plot path"
        );
        if server.party.table.is_none() {
            server.party.table = Some(tsl_formats::save::PartyTable {
                pc_name: String::new(),
                credits: 500,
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
        }
        let mut r = Runner::new(server, defs);
        let plot_exo = Some(JRL_OND_DIP.as_bytes().to_vec());
        let table_state = |runner: &Runner| -> Option<i64> {
            runner
                .server
                .party
                .table
                .as_ref()?
                .journal
                .iter()
                .find(|e| e.plot_id.eq_ignore_ascii_case(JRL_OND_DIP))
                .map(|e| e.state)
        };

        // 1. Fresh quest progression with real retail global.jrl: 10 -> 20 -> 30 -> 40!
        run_custom_dialogue_script(&mut r, S_ACT_ACCEPT, 0);
        assert_eq!(r.server.party.journal.state_of(&plot_exo), 10);
        assert_eq!(table_state(&r), Some(10), "table.journal must advance to 10 (Cantina)");
        assert!(custom_journal_entry(JRL_OND_DIP, 10).unwrap().1.contains("Citadel Station Cantina"));

        run_custom_dialogue_script(&mut r, S_ACT_R_COMP, 0);
        assert_eq!(r.server.party.journal.state_of(&plot_exo), 20);
        assert_eq!(table_state(&r), Some(20), "table.journal must advance to 20 (Cantina courier)");
        assert!(custom_journal_entry(JRL_OND_DIP, 20).unwrap().1.contains("Citadel Station Cantina"));

        run_custom_dialogue_script(&mut r, S_ACT_C_PEACE, 0);
        assert_eq!(r.server.party.journal.state_of(&plot_exo), 30);
        assert_eq!(table_state(&r), Some(30));

        run_custom_dialogue_script(&mut r, S_ACT_RES_LS, 0);
        assert_eq!(r.server.party.journal.state_of(&plot_exo), 40);
        assert_eq!(table_state(&r), Some(40));
        let idx = r.server.party.journal.find(&plot_exo).unwrap();
        assert!(r.server.party.journal.entries[idx].end(), "completed quest must set flag::END");

        // 2. Save/Load round-trip via journal::load with real global.jrl preserves state 40 & END!
        crate::journal::load(&mut r.server);
        assert_eq!(r.server.party.journal.state_of(&plot_exo), 40);
        assert_eq!(table_state(&r), Some(40));
        let idx = r.server.party.journal.find(&plot_exo).unwrap();
        assert!(r.server.party.journal.entries[idx].end(), "END bit must survive journal::load");

        // 3. Existing live save healing: PR_OND_DIP_Q == 1 with stuck state 0 (or -1) heals to 10!
        for stuck_state in [0i64, -1i64] {
            set_global(&mut r, GLOBAL_OND_DIP_Q, Q_ACCEPTED);
            set_global(&mut r, GLOBAL_OND_DIP_CLUE, 0);
            set_global(&mut r, GLOBAL_OND_DIP_END, END_NONE);
            r.server.party.table.as_mut().unwrap().journal = vec![
                tsl_formats::save::party::JournalEntry {
                    plot_id: JRL_OND_DIP.to_string(),
                    state: stuck_state,
                    date: 1,
                    time: 50,
                },
            ];
            crate::journal::load(&mut r.server);
            assert_eq!(table_state(&r), Some(stuck_state));
            ensure_module_hooks(&mut r);
            assert_eq!(
                r.server.party.journal.state_of(&plot_exo),
                10,
                "reconcile_journal must heal stuck state {stuck_state} -> 10 (Cantina)"
            );
            assert_eq!(table_state(&r), Some(10));
        }
    }

    #[test]
    fn talking_to_courier_and_using_relay_both_open_conversations() {
        // 1. Talking to `pr_ond_courier` in `207tel` via `Event::Dialogue` (with gui_state == 1
        //    and action_conversation == true, exactly as `AIActionDialogObject` delivers it!)
        {
            let mut r = make_runner("207tel", 300, 10, 10, 10, false);
            assert_eq!(ensure_module_hooks(&mut r), 1);
            let pc = crate::disturbances::exile_pc(&r).expect("pc");
            let cid = find_creature_by_tag(&r, TAG_OND_COURIER).expect("courier");
            r.server.dialogue.gui_state = 1;
            r.server.dialogue.action_conversation = true;
            r.server.dialogue.object_mut(cid).last_speaker = pc;
            let mut quiet = crate::script::Quiet;
            let ok = crate::dialogue::talk(&mut r, &mut quiet, pc, cid, "", false);
            assert!(ok, "talking to pr_ond_courier must start pr_ond_cour (notes={:?})", r.server.dialogue.notes);
            assert_eq!(crate::dialogue::running(&r), Some(cid));
            let view = crate::dialogue::view(&mut r).expect("active courier dialog view");
            assert_eq!(view.resref, DLG_OND_COURIER);
        }

        // 1b. Talking to `pr_ond_courier` with quest active (`Q_ACCEPTED`) opens E0 interrogation!
        {
            let mut r = make_runner("207tel", 300, 10, 10, 10, false);
            assert_eq!(ensure_module_hooks(&mut r), 1);
            set_global(&mut r, GLOBAL_OND_DIP_Q, Q_ACCEPTED);
            let pc = crate::disturbances::exile_pc(&r).expect("pc");
            let cid = find_creature_by_tag(&r, TAG_OND_COURIER).expect("courier");
            r.server.dialogue.gui_state = 1;
            r.server.dialogue.action_conversation = true;
            r.server.dialogue.object_mut(cid).last_speaker = pc;
            let mut quiet = crate::script::Quiet;
            assert!(crate::dialogue::talk(&mut r, &mut quiet, pc, cid, "", false));
            assert_eq!(crate::dialogue::running(&r), Some(cid));
            let view = crate::dialogue::view(&mut r).expect("active quest courier dialog view");
            assert_eq!(view.resref, DLG_OND_COURIER);
            assert!(
                r.server.dialogue.notes.iter().any(|n| matches!(
                    n,
                    crate::dialogue::Note::Script { name, result: Some(1), .. } if name == S_IS_ACTIVE
                )),
                "active quest must evaluate S_IS_ACTIVE == 1 and enter E0 interrogation (notes={:?})",
                r.server.dialogue.notes
            );
            let e0_replies = r
                .server
                .dialogue
                .custom_dlgs
                .get(DLG_OND_COURIER)
                .map(|d| d.entries[0].links.len())
                .unwrap_or(0);
            assert!(e0_replies >= 6, "active interrogation E0 must expose RPG skill/bribe/threaten replies");
        }

        // 2. Using `pr_ond_relay` in `209tel` via `OnUsed` (`S_OBJ_RELAY_USE`) starts `pr_ond_relay`
        {
            let mut r = make_runner("209tel", 300, 10, 10, 10, false);
            assert_eq!(ensure_module_hooks(&mut r), 1);
            let pid = find_placeable_by_tag(&r, TAG_OND_RELAY).expect("relay");
            assert!(r.server.ai.levels.contains_key(&pid), "relay must be registered in server.ai");
            let mut quiet = crate::script::Quiet;
            r.run_script(S_OBJ_RELAY_USE.as_bytes(), pid, &mut quiet);
            assert_eq!(crate::dialogue::running(&r), Some(pid));
            let view = crate::dialogue::view(&mut r).expect("active relay dialog view");
            assert_eq!(view.resref, DLG_OND_RELAY);
        }

        // 3. `Runner::action_call(..., "ActionStartConversation", ...)` actually queues DIALOG_OBJECT!
        {
            let mut r = make_runner("207tel", 300, 10, 10, 10, false);
            assert_eq!(ensure_module_hooks(&mut r), 1);
            let pc = crate::disturbances::exile_pc(&r).expect("pc");
            let cid = find_creature_by_tag(&r, TAG_OND_COURIER).expect("courier");
            let args = [
                Value::Object(pc),
                Value::String(DLG_OND_COURIER.to_string()),
                Value::Int(0),
                Value::Int(0),
                Value::Int(1),
            ];
            let res = r.action_call(cid, "ActionStartConversation", &args, None);
            assert!(matches!(res, crate::actions::Called::Done), "ActionStartConversation must be handled by action_call");
            assert_eq!(r.server.dialogue.gui_state, 1, "ActionStartConversation must raise gui_state");
            assert!(
                r.server
                    .state(cid)
                    .is_some_and(|s| s.actions.nodes.iter().any(|n| n.kind == tsl_nwscript::commands::actions::kind::DIALOG_OBJECT)),
                "ActionStartConversation must queue DIALOG_OBJECT on caller"
            );
        }
    }

    #[test]
    fn legacy_czerka_relay_migrates_out_of_hallway_to_north_wall() {
        let mut r = make_runner("209tel", 0, 0, 0, 0, false);
        // Seed a legacy save where `pr_ond_relay` still sat at `[6.00, -27.20, 0.0]` in front of Door_20.
        let id = ObjectId(0x8000_9911);
        let mut plc = tsl_world::Placeable::new(id);
        plc.object.tag = TAG_OND_RELAY.to_vec();
        plc.object.set_position([6.00f32, -27.20, 0.0].map(f32::to_bits), false);
        r.server.area.as_mut().unwrap().list.push(id);
        r.server.area.as_mut().unwrap().objects.insert(id, Thing::Placeable(Box::new(plc)));

        ensure_module_hooks(&mut r);

        let Some(Thing::Placeable(after)) = r.thing(id.0) else {
            panic!("relay should remain present in 209tel");
        };
        let pos = after.object.position();
        assert!((pos[0] - CZERKA_RELAY_POS[0]).abs() < 1e-4, "relay X migrated: {pos:?}");
        assert!((pos[1] - CZERKA_RELAY_POS[1]).abs() < 1e-4, "relay Y migrated flush to north wall: {pos:?}");
    }

    #[test]
    fn onderon_diplomat_rule8_pure_ascii_and_rule10_bespoke_vo_bindings() {
        assert!(
            include_str!("onderon_diplomat.rs").is_ascii(),
            "onderon_diplomat.rs must contain strictly zero non-ASCII bytes (Rule 8)"
        );

        let mut seen = std::collections::HashSet::new();

        let dip = build_onderon_diplomat_dlg();
        assert_eq!(dip.entries.len(), 20);
        for idx in 6..20 {
            let want = format!("pr_ond_vo_dip{:02}", idx - 5);
            let node = &dip.entries[idx];
            let got = res_text(&node.sound);
            assert_eq!(got, want, "ond_dip E{idx} must bind bespoke VO {want}");
            assert!(got.len() <= 16 && got.is_ascii() && got == got.to_ascii_lowercase());
            assert_eq!(node.no_vo, 0, "ond_dip E{idx} must set no_vo = 0");
            assert_eq!(node.sound_exists, 1, "ond_dip E{idx} must set sound_exists = 1");
            assert_eq!(node.wait_flags, 2, "ond_dip E{idx} must set wait_flags = 2");
            assert!(seen.insert(got), "duplicate custom VO binding on ond_dip E{idx}");
        }

        let cour = build_vaklu_courier_dlg();
        assert_eq!(cour.entries.len(), 8);
        for (idx, node) in cour.entries.iter().enumerate() {
            let want = format!("pr_ond_vo_cur{:02}", idx + 1);
            let got = res_text(&node.sound);
            assert_eq!(got, want, "pr_ond_cour E{idx} must bind bespoke VO {want}");
            assert!(got.len() <= 16 && got.is_ascii() && got == got.to_ascii_lowercase());
            assert_eq!(node.no_vo, 0, "pr_ond_cour E{idx} must set no_vo = 0");
            assert_eq!(node.sound_exists, 1, "pr_ond_cour E{idx} must set sound_exists = 1");
            assert_eq!(node.wait_flags, 2, "pr_ond_cour E{idx} must set wait_flags = 2");
            assert!(seen.insert(got), "duplicate custom VO binding on pr_ond_cour E{idx}");
        }

        let relay = build_diplomatic_relay_dlg();
        for (idx, node) in relay.entries.iter().enumerate() {
            assert_eq!(res_text(&node.sound), "", "pr_ond_relay E{idx} must stay silent");
            assert_eq!(node.no_vo, 1, "pr_ond_relay E{idx} must set no_vo = 1");
            assert_eq!(node.sound_exists, 0, "pr_ond_relay E{idx} must set sound_exists = 0");
        }

        assert_eq!(seen.len(), 22, "all 22 custom spoken nodes must have unique bespoke VO ResRefs");
    }
}
