//! Project Redemption — Undivided (Purple) Force Alignment Path:
//! 1. **Alignment State & Purple Aura Tiers (`undivided_tier`)**:
//!    Recognizes players walking the Undivided Force path—either through explicit Undivided
//!    choices (`PR_UNDIVIDED_PTS >= 1`) or disciplined mastery across both poles (`G_PC_Light_Total`
//!    and `G_PC_Dark_Total` while holding balanced alignment).
//! 2. **Kreia's Undivided Philosophy Dialogue (`pr_und_kreia`)**:
//!    Reflects her signature thesis (*"From such small acts, from such critical points, the
//!    universe and its masses may be moved..."*) adapted specifically for an Exile who refuses
//!    to be owned by either Light or Dark.
//! 3. **Party Member Reactions (`pr_und_party`)**:
//!    Companion reactions to the Exile's violet Undivided presence (parallel to vanilla's Light
//!    Side *"you're glowing"* and Dark Side corruption remarks) for Atton, Bao-Dur, Handmaiden,
//!    Visas Marr, Mira, and Disciple.
//! 4. **Visas Marr's Ravager (`851nih`, room `851nih46`) Purple Meditation Scene**:
//!    Preserves vanilla Light Side (blue smoke) and Dark Side (red smoke) 100% untouched; when
//!    Visas/Exile walks the Undivided path, tints `851nih46`'s meditation smoke royal purple
//!    (`[0.64, 0.24, 0.94]`) and delivers her serene surrender to the Force at peace with both
//!    Light and Dark.

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::phase_a::{GLOBAL_UNDIVIDED_PTS, active_module_lower};
use crate::script::Runner;
use crate::server::Server;

/// Persistent bitmask tracking Undivided path reactions (`<= 21` ASCII bytes):
/// - bit 0 (`1`): Kreia's "small acts / critical points" Undivided philosophy scene played
/// - bit 1 (`2`): Party companion Undivided aura reaction ("violet stillness") played
/// - bit 2 (`4`): Visas Marr's Ravager (`851nih`) purple meditation completed
pub const GLOBAL_UND_REAC_MASK: &str = "PR_UND_REAC_MASK";

pub const REAC_KREIA_BIT: u8 = 1 << 0;
pub const REAC_PARTY_BIT: u8 = 1 << 1;
pub const REAC_VISAS_MEDIT_BIT: u8 = 1 << 2;

pub const DLG_UND_KREIA: &str = "pr_und_kreia";
pub const DLG_UND_PARTY: &str = "pr_und_party";

// Custom dialogue scripts (<= 16 ASCII bytes)
const S_UND_KRE_INF2: &str = "pr_und_kre_i2";
const S_UND_KRE_INF1: &str = "pr_und_kre_i1";
const S_UND_KRE_PTS: &str = "pr_und_kre_pt";

const S_UND_HAS_ATT: &str = "pr_und_has_att";
const S_UND_HAS_BAO: &str = "pr_und_has_bao";
const S_UND_HAS_HND: &str = "pr_und_has_hnd";
const S_UND_HAS_VIS: &str = "pr_und_has_vis";
const S_UND_HAS_MIR: &str = "pr_und_has_mir";
const S_UND_HAS_DIS: &str = "pr_und_has_dis";
const S_UND_PTY_END: &str = "pr_und_pty_end";

const S_VIS_UND_FX: &str = "pr_vis_und_fx";
const S_VIS_UND_END: &str = "pr_vis_und_end";

/// Royal amethyst smoke color for Visas's Ravager (`851nih46`) Undivided meditation.
pub const VISAS_PURPLE_SMOKE_RGB: [f32; 3] = [0.64, 0.24, 0.94];

fn ensure_number_global(server: &mut Server, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&server.globals, bytes).is_none() {
        let _ = globals::add(&mut server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(server: &mut Server) {
    ensure_number_global(server, GLOBAL_UNDIVIDED_PTS);
    ensure_number_global(server, GLOBAL_UND_REAC_MASK);
}

pub fn get_global(server: &Server, name: &str) -> u8 {
    globals::get_value_number(&server.globals, name.as_bytes()).1
}

pub fn set_global(server: &mut Server, name: &str, value: u8) {
    ensure_number_global(server, name);
    globals::set_value_number(&mut server.globals, name.as_bytes(), value);
}

/// Returns the creature's Undivided (Purple) Force alignment tier:
/// - `0`: Pure Light / Pure Dark / Unawakened Neutral
/// - `1`: Awakened Undivided (amethyst balance aura)
/// - `2`: Deep Undivided Mastery (sovereign stillness)
///
/// Applies to the Exile (`party.creatures[0]` / `is_pc != 0`) and Visas Marr (through the Force
/// bond when her own alignment is balanced or the Exile reaches Tier 2).
pub fn undivided_tier(server: &Server, creature_id: u32) -> u8 {
    let und_pts = get_global(server, GLOBAL_UNDIVIDED_PTS);
    let ls_tot = get_global(server, "G_PC_Light_Total");
    let ds_tot = get_global(server, "G_PC_Dark_Total");

    let pc_id = server.party.creatures.first().copied();
    let Some(area) = server.area.as_ref() else {
        return 0;
    };
    let Some(cr) = area.creature(ObjectId(creature_id)) else {
        return 0;
    };
    let tag = &cr.data.object.tag;
    let is_pc = pc_id == Some(creature_id) || cr.data.stats.is_pc != 0;
    let is_visas = tag.eq_ignore_ascii_case(b"visasmarr");

    if is_pc {
        let ge = cr.data.stats.good_evil;
        let balanced = (30..=70).contains(&ge);
        if und_pts >= 3
            || (und_pts >= 1 && ls_tot >= 20 && ds_tot >= 20 && balanced)
            || (ls_tot >= 35 && ds_tot >= 35 && (40..=60).contains(&ge))
        {
            return 2;
        }
        if und_pts >= 1 || (ls_tot >= 12 && ds_tot >= 12 && (35..=65).contains(&ge)) {
            return 1;
        }
        return 0;
    }

    if is_visas {
        let pc_tier = pc_id.map_or(0, |id| undivided_tier(server, id));
        let ge = cr.data.stats.good_evil;
        if pc_tier >= 2 {
            return 2;
        }
        if (pc_tier >= 1 || und_pts >= 1) && (30..=70).contains(&ge) {
            return 1;
        }
    }
    0
}

/// Returns `true` when Visas Marr's Ravager (`851nih`) meditation scene should play the Undivided
/// Purple branch instead of vanilla Light Side (blue smoke) or Dark Side (red smoke).
pub fn is_visas_undivided(server: &Server) -> bool {
    let pc_id = server.party.creatures.first().copied();
    let pc_tier = pc_id.map_or(0, |id| undivided_tier(server, id));
    if pc_tier >= 2 {
        return true;
    }
    let visas_ge = server.area.as_ref().and_then(|area| {
        area.objects.values().find_map(|t| match t {
            Thing::Creature(c) if c.data.object.tag.eq_ignore_ascii_case(b"visasmarr") => {
                Some(c.data.stats.good_evil)
            }
            _ => None,
        })
    });
    if let Some(ge) = visas_ge {
        // Explicit Light Side (>70) or Dark Side (<30) Visas stays vanilla blue/red unless PC
        // reached Tier 2 Deep Undivided mastery; balanced Visas (30..=70) + Undivided PC enters Purple!
        return pc_tier >= 1 && (30..=70).contains(&ge);
    }
    pc_tier >= 1
}

/// Registers Undivided custom dialogues (`pr_und_kreia`, `pr_und_party`) and globals.
pub fn ensure_module_hooks(runner: &mut Runner) {
    ensure_globals(&mut runner.server);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_UND_KREIA, build_kreia_undivided_dlg());
    d.register_custom_dlg(DLG_UND_PARTY, build_party_undivided_dlg());
}

fn find_companion(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.objects.iter().find_map(|(&oid, thing)| match thing {
        Thing::Creature(c)
            if c.data.object.tag.eq_ignore_ascii_case(tag) && c.data.object.current_hp > 0 =>
        {
            Some(oid.0)
        }
        _ => None,
    })
}

fn is_safe_reaction_hub(module: &str) -> bool {
    matches!(
        module,
        "003ebo" | "202tel" | "203tel" | "207tel" | "301nar" | "601dan" | "502ond"
    )
}

/// Polled during calm hub exploration (non-combat, no active dialogue/cutscene): triggers Kreia's
/// Undivided philosophy conversation and a party companion's reaction once the Exile enters
/// Undivided (Purple) alignment.
pub fn poll_undivided_reactions(runner: &mut Runner) -> bool {
    if runner.server.dialogue.gui_state != 0 || crate::dialogue::running(runner).is_some() {
        return false;
    }
    let _ = crate::faction_bridge::poll_and_sync(runner);
    if crate::faction_bridge::poll_reputation_intro(runner) {
        return true;
    }
    if crate::telos_tsf_dispatch::poll_tsf_orbital_hail(runner) {
        return true;
    }
    let module = active_module_lower(runner);
    if !is_safe_reaction_hub(&module) {
        return false;
    }
    let Some(&pc) = runner.server.party.creatures.first() else {
        return false;
    };
    if undivided_tier(&runner.server, pc) == 0 {
        return false;
    }
    // Never interrupt combat or active 1v1 fighting bouts.
    if crate::phase_a::active_solo_ring_bout_in_server(&runner.server) {
        return false;
    }
    let in_combat = runner.server.area.as_ref().is_some_and(|a| {
        a.objects.values().any(|t| match t {
            Thing::Creature(c) => {
                c.data.object.current_hp > 0
                    && c.data.stats.faction == 1
                    && c.data.party_member == 0
            }
            _ => false,
        })
    });
    if in_combat {
        return false;
    }

    ensure_module_hooks(runner);
    let mask = get_global(&runner.server, GLOBAL_UND_REAC_MASK);

    // 1. Kreia's "from such small acts, from such critical points" Undivided dialogue.
    if (mask & REAC_KREIA_BIT) == 0
        && let Some(kreia) = find_companion(runner, b"kreia")
    {
        set_global(&mut runner.server, GLOBAL_UND_REAC_MASK, mask | REAC_KREIA_BIT);
        queue_conversation(runner, kreia, pc, DLG_UND_KREIA);
        println!("undivided: triggered Kreia Undivided philosophy scene ({DLG_UND_KREIA})");
        return true;
    }

    // 2. Party companion Undivided aura reaction (Atton / Bao-Dur / Handmaiden / Visas / Mira / Disciple).
    if (mask & REAC_PARTY_BIT) == 0 {
        for tag in [
            &b"atton"[..],
            b"baodur",
            b"handmaiden",
            b"visasmarr",
            b"mira",
            b"disciple",
        ] {
            if let Some(comp) = find_companion(runner, tag) {
                set_global(&mut runner.server, GLOBAL_UND_REAC_MASK, mask | REAC_PARTY_BIT);
                queue_conversation(runner, comp, pc, DLG_UND_PARTY);
                println!(
                    "undivided: triggered companion reaction ({}) via {DLG_UND_PARTY}",
                    String::from_utf8_lossy(tag)
                );
                return true;
            }
        }
    }

    false
}

fn queue_conversation(runner: &mut Runner, owner: u32, pc: u32, dlg_resref: &str) {
    let mut args = vec![
        Value::Object(pc),
        Value::String(dlg_resref.to_string()),
        Value::Int(0),
        Value::Int(0),
        Value::Int(0),
    ];
    args.extend((0..6).map(|_| Value::String(String::new())));
    args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
    let _ = runner.action_call(owner, "ActionStartConversation", &args, None);
}

// --- Custom Dialogue Script Dispatcher --------------------------------------------------------------

fn award_xp(runner: &mut Runner, owner: u32, xp: i32) {
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let _ = runner.engine_call("GiveXPToCreature", &[Value::Object(exile), Value::Int(xp)], owner);
}

fn adjust_kreia_influence(runner: &mut Runner, delta: i64) {
    // NPC_KREIA == 6 in PARTYTABLE.res `influence` array.
    let prev_raw = if let Some(table) = runner.server.party.table.as_mut()
        && let Some(slot) = table.influence.get_mut(6)
    {
        let prev = *slot as i32;
        let cur = if prev < 0 { 50 } else { prev as i64 };
        *slot = (cur + delta).clamp(0, 100);
        // Push Influence Gained summary notice (`event::INFLUENCE_GAINED = 9`, npc bit 6).
        if delta > 0 {
            runner.server.summary_events.push((9, 6));
        }
        Some(prev)
    } else {
        None
    };
    if let Some(prev) = prev_raw {
        crate::party_world::record_kreia_influence_delta(runner, prev, delta as i32);
    }
}

/// Dispatches Undivided custom dialogue conditionals & action scripts (`dialogue::run_vm`).
pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        S_UND_KRE_INF2 => {
            adjust_kreia_influence(runner, 8);
            award_xp(runner, owner, 500);
            Some(None)
        }
        S_UND_KRE_INF1 => {
            adjust_kreia_influence(runner, 4);
            award_xp(runner, owner, 500);
            Some(None)
        }
        S_UND_KRE_PTS => {
            let next = get_global(&runner.server, GLOBAL_UNDIVIDED_PTS).saturating_add(1);
            set_global(&mut runner.server, GLOBAL_UNDIVIDED_PTS, next);
            adjust_kreia_influence(runner, 4);
            award_xp(runner, owner, 500);
            Some(None)
        }
        S_UND_HAS_ATT => Some(Some(i32::from(find_companion(runner, b"atton").is_some()))),
        S_UND_HAS_BAO => Some(Some(i32::from(find_companion(runner, b"baodur").is_some()))),
        S_UND_HAS_HND => Some(Some(i32::from(find_companion(runner, b"handmaiden").is_some()))),
        S_UND_HAS_VIS => Some(Some(i32::from(find_companion(runner, b"visasmarr").is_some()))),
        S_UND_HAS_MIR => Some(Some(i32::from(find_companion(runner, b"mira").is_some()))),
        S_UND_HAS_DIS => Some(Some(i32::from(find_companion(runner, b"disciple").is_some()))),
        S_UND_PTY_END => {
            award_xp(runner, owner, 250);
            Some(None)
        }
        S_VIS_UND_FX => {
            // Set royal purple smoke emitter tint on room `851nih46` and invoke vanilla calm
            // meditation animation `a_visas_cs2(5)` (peaceful Force resonance, NOT dark scream!).
            runner.server.cutscene.room_emitter_tint =
                Some(("851nih46".to_string(), VISAS_PURPLE_SMOKE_RGB));
            runner.server.script_params = [5, 0, 0, 0, 0];
            runner.server.script_params_unknown = false;
            let mut quiet = crate::script::Quiet;
            let _ = runner.run_script(b"a_visas_cs2", owner, &mut quiet);
            println!("undivided: 851nih46 Visas meditation tinted PURPLE smoke [0.64, 0.24, 0.94]");
            Some(None)
        }
        S_VIS_UND_END => {
            // Clear custom purple smoke override cleanly as Visas exits the meditation chamber,
            // fire vanilla `a_visas_cs2(2)` cleanup, and award serene Force mastery (+50 Max FP).
            runner.server.cutscene.room_emitter_tint = None;
            let mask = get_global(&runner.server, GLOBAL_UND_REAC_MASK);
            set_global(&mut runner.server, GLOBAL_UND_REAC_MASK, mask | REAC_VISAS_MEDIT_BIT);
            let next = get_global(&runner.server, GLOBAL_UNDIVIDED_PTS).saturating_add(1);
            set_global(&mut runner.server, GLOBAL_UNDIVIDED_PTS, next);
            // Grant +50 bonus Max Force Points to Visas and Exile (matching vanilla meditation reward).
            if let Some(area) = runner.server.area.as_mut() {
                for thing in area.objects.values_mut() {
                    if let Thing::Creature(c) = thing
                        && (c.data.object.tag.eq_ignore_ascii_case(b"visasmarr")
                            || c.data.stats.is_pc != 0)
                    {
                        c.data.bonus_force_points = c.data.bonus_force_points.saturating_add(50);
                    }
                }
            }
            runner.server.summary_events.push((0xb, 50)); // event::FP_GAINED
            runner.server.script_params = [2, 0, 0, 0, 0];
            runner.server.script_params_unknown = false;
            let mut quiet = crate::script::Quiet;
            let _ = runner.run_script(b"a_visas_cs2", owner, &mut quiet);
            println!("undivided: Visas Ravager purple meditation completed (+50 Max FP)");
            Some(None)
        }
        _ => None,
    }
}

// --- Programmatic DLG Builders ----------------------------------------------------------------------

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

fn loc(text: &str) -> Option<LocText> {
    Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, text.as_bytes().to_vec())],
    })
}

fn res(s: &str) -> Res {
    if s.is_empty() { [0; 16] } else { res_from_text(s.as_bytes()) }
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

fn entry_node(speaker: &str, text: &str, script: &str, links: Vec<Link>) -> Node {
    let link_count = links.len() as u32;
    Node {
        speaker: speaker.as_bytes().to_vec(),
        text: loc(text),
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
    entry_node("", text, script, links)
}

fn make_dlg(resref: &str, starting: Vec<Link>, entries: Vec<Node>, replies: Vec<Node>) -> Dlg {
    let r = res(resref);
    let cycle = angle_cycle(&r);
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

/// Patches vanilla `851medit.dlg` IN MEMORY when Visas/Exile walks the Undivided (Purple) path:
/// keeps E00..E03 (authentic retail Visas voice-over & Force Sight wall runes!) completely intact,
/// then branches into the royal-purple smoke meditation delivering Jack's exact serenity monologue.
pub fn patch_visas_meditation_dlg(vanilla: &Dlg) -> Dlg {
    let mut patched = vanilla.clone();
    if patched.entries.len() < 14 {
        return patched;
    }
    let e_u0_idx = patched.entries.len() as u32;
    let e_u1_idx = e_u0_idx + 1;
    let e_u2_idx = e_u0_idx + 2;
    let e_u3_idx = e_u0_idx + 3;

    // Copy authentic retail E13 VO_ResRef ("Where once there was a world that was strong in the Force...")
    let mut e_u0 = patched.entries[13].clone();
    e_u0.script = res(S_VIS_UND_FX);
    e_u0.script2 = [0; 16];

    let r_u0_idx = patched.replies.len() as u32;
    let r_u1_idx = r_u0_idx + 1;
    let r_u2_idx = r_u0_idx + 2;

    e_u0.links = vec![rlink(r_u0_idx)];
    e_u0.link_count = 1;

    let e_u1 = entry_node(
        "VisasMarr",
        "The will we have is limited. Katarr brought me sorrow and pain; can I ever forgive the universe for destroying my people?",
        "",
        vec![rlink(r_u1_idx)],
    );
    let e_u2 = entry_node(
        "VisasMarr",
        "Whether I do or not is irrelevant; the Force had willed it to be so, and I surrender my will to the Force.",
        "",
        vec![rlink(r_u2_idx)],
    );
    let e_u3 = entry_node(
        "VisasMarr",
        "In stillness between light and shadow, Katarr is at rest -- and this body is a prison no longer.",
        S_VIS_UND_END,
        vec![],
    );

    patched.entries.push(e_u0);
    patched.entries.push(e_u1);
    patched.entries.push(e_u2);
    patched.entries.push(e_u3);
    patched.entry_count = patched.entries.len() as u32;

    // Silent cutscene continuation reply links between E_U0 -> E_U1 -> E_U2 -> E_U3
    patched.replies.push(reply_node("", "", vec![rlink(e_u1_idx)]));
    patched.replies.push(reply_node("", "", vec![rlink(e_u2_idx)]));
    patched.replies.push(reply_node("", "", vec![rlink(e_u3_idx)]));

    // Re-point E03's continuation reply so after the shared chamber glow (`E00..E03`), Visas enters E_U0.
    let r_from_e3_idx = patched.replies.len() as u32;
    patched.replies.push(reply_node("", "", vec![rlink(e_u0_idx)]));
    patched.reply_count = patched.replies.len() as u32;
    patched.entries[3].links = vec![rlink(r_from_e3_idx)];
    patched.entries[3].link_count = 1;
    patched
}

/// Kreia's signature Undivided philosophy conversation (`pr_und_kreia`).
pub fn build_kreia_undivided_dlg() -> Dlg {
    let entries = vec![
        // E0: Opening observation
        entry_node(
            "kreia",
            "Do you feel it now, Exile? Neither the blinding charity of the Jedi nor the frantic, gnawing hunger of the Sith...",
            "",
            vec![rlink(0)],
        ),
        // E1: Kreia's signature thesis adapted for the Undivided path
        entry_node(
            "kreia",
            "From such small acts -- from such critical points -- the universe and its masses may be moved. Cast too fiercely into the Light, and you breed weakness and dependence; plunge too recklessly into the Dark, and you become a slave to your own passions.",
            "",
            vec![rlink(1)],
        ),
        // E2: Recognition of the Purple / Undivided stillness
        entry_node(
            "kreia",
            "Yet you have stood upon the narrow ridge between them, refusing to yield your will to either echo. Even the Force bends strangely around you now -- neither golden nor crimson, but a quiet violet stillness.",
            "",
            vec![rlink(2), rlink(3), rlink(4)],
        ),
        // E3: Sovereign Will reply
        entry_node(
            "kreia",
            "Good. A Jedi kneels to an abstract code; a Sith kneels to rage. Only one who sees the whole board without flinching can ever hope to stand unbroken when the echoes converge.",
            S_UND_KRE_INF2,
            vec![],
        ),
        // E4: Clear-eyed balance reply
        entry_node(
            "kreia",
            "Then hold fast to that clarity. Compassion without discipline destroys as surely as cruelty without purpose. Walk the center, and let both Orders wonder what you have become.",
            S_UND_KRE_INF1,
            vec![],
        ),
        // E5: Surrender to the Whole reply
        entry_node(
            "kreia",
            "Curious... to surrender not to Light nor Dark, but to the undivided current beneath them both. Perhaps there is still something you may teach even me. We shall see what comes of it.",
            S_UND_KRE_PTS,
            vec![],
        ),
    ];
    let replies = vec![
        reply_node("[Continue]", "", vec![rlink(1)]),
        reply_node("[Continue]", "", vec![rlink(2)]),
        reply_node(
            "I refuse to be owned by either the Jedi or the Sith. Every choice has to be weighed on its own consequences.",
            "",
            vec![rlink(3)],
        ),
        reply_node(
            "Balance isn't indifference, Kreia -- it's acting with clear eyes instead of blind dogma or rage.",
            "",
            vec![rlink(4)],
        ),
        reply_node(
            "Light and Dark are halves of one current. I won't tear the Force apart to satisfy either side.",
            "",
            vec![rlink(5)],
        ),
    ];
    make_dlg(DLG_UND_KREIA, vec![rlink(0)], entries, replies)
}

/// Party member reactions to the Exile's Purple / Undivided aura (`pr_und_party`).
pub fn build_party_undivided_dlg() -> Dlg {
    let entries = vec![
        // E0: Atton
        entry_node(
            "atton",
            "Whoa -- hold on a second. Did you just... no, seriously, look at yourself. Usually when Jedi go off the deep end they either start glowing like a Corellian sunlamp or looking like they haven't slept since the Mandalorian Wars. You? It's like violet static before a storm. Kinda unnerving... in a good way.",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E1: Bao-Dur
        entry_node(
            "baodur",
            "General... my sensors aren't reading anything wrong with your vitals, yet the air around you feels completely still. Like the eye of an ion storm on Malachor, without the screaming. Neither light nor shadow -- just whole.",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E2: Handmaiden
        entry_node(
            "handmaiden",
            "My sisters taught that any path outside the Light leads inevitably to rot and corruption. Yet I watch you move, and there is no taint in you -- only a centered violet calm I have never seen in Atris's records.",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E3: Visas Marr
        entry_node(
            "visasmarr",
            "Through the Force, most beings burn stark white or jagged crimson. When I look upon you now, I see neither flame -- only deep twilight amethyst, unshaken by fear or desire. It is... quiet.",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E4: Mira
        entry_node(
            "mira",
            "Hey, don't look now, but you're giving off a weird purple sheen -- not the blinding Jedi halo and not the Sith-creepiness either. Whatever you're doing with the Force, at least it doesn't make you preach at me.",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E5: Disciple
        entry_node(
            "disciple",
            "Remarkable... the ancient archives spoke of rare Force-sensitives who harmonized both poles without fracturing their minds. There is a violet resonance around you that defies every Jedi classification.",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E6: Closing acknowledgment
        entry_node(
            "",
            "Whatever path you're carving out there, I'm with you. Just try not to let Kreia turn it into another three-hour lecture.",
            S_UND_PTY_END,
            vec![],
        ),
    ];
    let replies = vec![
        reply_node("I feel clearer than I have since before Malachor. Neither pulled by anger nor blinded by rigid rules.", "", vec![rlink(6)]),
        reply_node("Don't worry about the color of the aura -- just stay sharp.", "", vec![rlink(6)]),
    ];
    let starts = vec![
        link(0, S_UND_HAS_ATT),
        link(1, S_UND_HAS_BAO),
        link(2, S_UND_HAS_HND),
        link(3, S_UND_HAS_VIS),
        link(4, S_UND_HAS_MIR),
        link(5, S_UND_HAS_DIS),
    ];
    make_dlg(DLG_UND_PARTY, starts, entries, replies)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undivided_tier_distinguishes_pure_light_dark_and_purple() {
        let mut s = Server::blank_for_test();
        let pc_id = ObjectId(0x8000_0000);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.stats.is_pc = 1;
        pc.stats.good_evil = 50;
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let wm = tsl_walkmesh::Area::new(&tsl_formats::lyt::Layout::default(), tsl_walkmesh::SurfaceMaterials::from_masks(masks), |_| Ok(None)).unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), wm);
        area.objects.insert(
            pc_id,
            Thing::Creature(Box::new(crate::area::Creature {
                data: pc,
                pathfind: tsl_walkmesh::Walker::new(pc_id.0, 0.4, 0.4, 1.8),
            })),
        );
        s.area = Some(area);
        s.party.creatures.push(pc_id.0);

        // Fresh neutral character: tier 0
        assert_eq!(undivided_tier(&s, pc_id.0), 0);

        // 1 Undivided point -> Tier 1 Purple
        set_global(&mut s, GLOBAL_UNDIVIDED_PTS, 1);
        assert_eq!(undivided_tier(&s, pc_id.0), 1);

        // 3 Undivided points -> Tier 2 Deep Undivided Mastery
        set_global(&mut s, GLOBAL_UNDIVIDED_PTS, 3);
        assert_eq!(undivided_tier(&s, pc_id.0), 2);
    }

    #[test]
    fn kreia_and_party_dlgs_contain_expected_lines() {
        let k = build_kreia_undivided_dlg();
        assert!(k.entries.iter().any(|e| {
            e.text
                .as_ref()
                .and_then(|t| t.strings.first())
                .is_some_and(|(_, b)| String::from_utf8_lossy(b).contains("From such small acts"))
        }));
        let p = build_party_undivided_dlg();
        assert_eq!(p.starting.len(), 6);
    }
}
