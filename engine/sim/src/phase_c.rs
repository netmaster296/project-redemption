//! Project Redemption — Expansion Phase C (Part 1):
//! **Echoes of the Mandalorian Wars — Tactical Savant (`PR_INT_COMBAT`)**
//!
//! Interactive **Mandalorian Wars Tactical Holoprojector** (`pr_tact_holo.glb`) stationed in
//! Peragus Hangar (`106per`, `[15.5, -11.5, 0.8569]`) and aboard the Ebon Hawk (`003ebo`,
//! `[44.0, 44.0, 1.8000]`). Reliving the Exile's tactical command echoes from Malachor V under
//! Revan permanently unlocks **`PR_INT_COMBAT = 1`**, adding the character's positive Intelligence
//! modifier directly to:
//! - **Attack Roll (To-Hit):** `+max(0, INT_mod)` in BOTH Classic d20 & Redeemed Action Combat
//! - **Combat Damage:** `+max(0, INT_mod)` (`* 1.5` in Redeemed Combat scale)
//! - **Defense / AC:** `+ceil(max(0, INT_mod) / 2)`
//!
//! Zero retail game files on disk are modified; all globals (`<= 21` ASCII bytes) persist natively
//! through `GLOBALVARS.res`.

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::phase_a::{PhaseALight, active_module_lower};
use crate::script::Runner;

/// Persistent global (`<= 21` ASCII bytes): `1` once the Exile completes the Mandalorian Wars
/// Tactical Holoprojector plot beat, adding positive INT modifier to Combat Attack, Damage, & AC.
pub const GLOBAL_INT_COMBAT: &str = "PR_INT_COMBAT";

pub const DLG_TACT_HOLO: &str = "pr_tact_holo";
pub const TPL_TACT_HOLO: &str = "pr_tact_holo";
pub const TAG_TACT_HOLO: &[u8] = b"pr_tact_holo";

const S_OBJ_TACT_USE: &str = "pr_tact_use";
const S_INT_IS_DONE: &str = "pr_int_is_dn";
const S_INT_CHK_12: &str = "pr_int_chk12";
const S_INT_UNLOCK: &str = "pr_int_unlk";

const PLC_APP_COMP_PANEL: u32 = 23;
const FACTION_STANDARD_NEUTRAL: u32 = 5;

const PER_HANGAR_Z: f32 = 0.8569;
const EBO_HOLD_Z: f32 = 1.8000;

pub fn is_phase_c_module(module: &str) -> bool {
    matches!(module.to_ascii_lowercase().as_str(), "106per" | "003ebo")
}

pub fn module_lights(module: &str) -> Vec<PhaseALight> {
    match module.to_ascii_lowercase().as_str() {
        "106per" => vec![PhaseALight {
            position: [15.5, -11.5, PER_HANGAR_Z + 2.0],
            colour: [0.24, 0.86, 1.0],
            radius: 7.5,
        }],
        "003ebo" => vec![PhaseALight {
            position: [44.0, 44.0, EBO_HOLD_Z + 1.9],
            colour: [0.28, 0.86, 1.0],
            radius: 6.5,
        }],
        _ => Vec::new(),
    }
}

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    ensure_number_global(runner, GLOBAL_INT_COMBAT);
}

pub fn get_global(runner: &Runner, name: &str) -> u8 {
    globals::get_value_number(&runner.server.globals, name.as_bytes()).1
}

pub fn set_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(runner, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
}

/// Returns `true` once the Mandalorian Wars Tactical Savant (`PR_INT_COMBAT`) plot beat is unlocked.
pub fn is_int_combat_unlocked(runner: &Runner) -> bool {
    get_global(runner, GLOBAL_INT_COMBAT) > 0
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

pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    if name != S_OBJ_TACT_USE {
        return false;
    }
    register_dialogues(runner);
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return true;
    };
    let mut args = vec![
        Value::Object(pc),
        Value::String(DLG_TACT_HOLO.to_string()),
        Value::Int(0),
        Value::Int(0),
        Value::Int(0),
    ];
    args.extend((0..6).map(|_| Value::String(String::new())));
    args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
    let _ = runner.action_call(self_object, "ActionStartConversation", &args, None);
    true
}

pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        S_INT_IS_DONE => Some(Some(i32::from(is_int_combat_unlocked(runner)))),
        S_INT_CHK_12 => {
            let speaker = crate::disturbances::active_speaker(runner, owner);
            let int_score = speaker
                .and_then(|id| runner.creature_of(id))
                .map_or(10, |c| c.data.stats.abilities[2]);
            Some(Some(i32::from(int_score >= 12)))
        }
        S_INT_UNLOCK => {
            ensure_globals(runner);
            if !is_int_combat_unlocked(runner) {
                set_global(runner, GLOBAL_INT_COMBAT, 1);
                award_xp(runner, owner, 500);
                println!("phase_c: Tactical Savant (PR_INT_COMBAT=1) unlocked! (+INT mod to Attack, Damage & AC)");
            }
            Some(None)
        }
        _ => None,
    }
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

fn find_placeable_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

fn spawn_tactical_holo(runner: &mut Runner, pos: [f32; 3], bearing_rad: f32) -> u32 {
    if let Some(existing) = find_placeable_by_tag(runner, TAG_TACT_HOLO) {
        return existing;
    }
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = TAG_TACT_HOLO.to_vec();
    p.template = resref16(TPL_TACT_HOLO);
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, b"Mandalorian Wars Tactical Holoprojector".to_vec())],
        fetched: false,
    };
    p.appearance = PLC_APP_COMP_PANEL;
    p.object.set_position(pos.map(f32::to_bits), false);
    p.object
        .set_orientation([bearing_rad.cos(), bearing_rad.sin(), 0.0].map(f32::to_bits));
    p.bearing = bearing_rad.to_bits();
    p.faction = FACTION_STANDARD_NEUTRAL;
    p.useable = 1;
    p.has_inventory = 0;
    p.is_static = 0;
    p.object.plot = 1;
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    p.conversation = resref16(DLG_TACT_HOLO);
    for slot in &mut p.scripts {
        slot.clear();
    }
    p.scripts[12] = S_OBJ_TACT_USE.as_bytes().to_vec();
    runner.server.module.tags.add(&p.object.tag, id.0);
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        area.objects.insert(id, Thing::Placeable(Box::new(p)));
        area.add_to_list(id);
    }
    id.0
}

pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    runner
        .server
        .dialogue
        .register_custom_dlg(DLG_TACT_HOLO, build_tactical_holo_dlg());
}

pub fn ensure_module_spawns(runner: &mut Runner) -> usize {
    let module = active_module_lower(runner);
    if !is_phase_c_module(&module) {
        return 0;
    }
    register_dialogues(runner);
    match module.as_str() {
        "106per" => {
            spawn_tactical_holo(runner, [15.5, -11.5, PER_HANGAR_Z], 0.45);
            1
        }
        "003ebo" => {
            spawn_tactical_holo(runner, [44.0, 44.0, EBO_HOLD_Z], -2.35);
            1
        }
        _ => 0,
    }
}

// --- Voiced `.dlg` Builder --------------------------------------------------------------------------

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

pub fn build_tactical_holo_dlg() -> Dlg {
    let cycle = angle_cycle(&[0; 16]);
    let entries = vec![
        // E0: Already unlocked revisit
        voiced_entry(
            "Tactical Savant protocol active. The lessons of the Mandalorian Wars endure in your stance, General... and somewhere beyond the Outer Rim, Revan's greater board still waits.",
            "pr_int_done",
            "",
            vec![rlink(3)],
        ),
        // E1: Initial Mandalorian Wars archive wake-up
        voiced_entry(
            "Mandalorian Wars tactical archive online. General... your command telemetry from Malachor Five and Onderon remains unsealed. Every duel you survived was won three moves before the blades ever crossed.",
            "pr_int_intro",
            "",
            vec![rlink(0), rlink(3)],
        ),
        // E2: Tactical Reflection -> Unlock INT-to-Combat!
        voiced_entry(
            "Study the battle-grid, General. Strength shatters a shield and speed wins a race... but intellect reads the flaw in an opponent's stance before they shift their weight. Remember how Revan taught you to read the whole board.",
            "pr_int_mem",
            "",
            vec![link(1, S_INT_CHK_12), rlink(2), rlink(3)],
        ),
        // E3: High-INT Tactical Savant unlock
        voiced_entry(
            "Tactical Precognition synchronized. Your mind and blade are one again, General. From this moment on, your Intelligence sharpens every attack roll, amplifies strike precision, and bolsters your defense.",
            "pr_int_pass",
            S_INT_UNLOCK,
            vec![rlink(3)],
        ),
        // E4: Disciplined Drill unlock (any build!)
        voiced_entry(
            "Discipline remembers the patterns of war. Channel your battlefield insight through your stance--your Intelligence now guides your strikes, weapon precision, and defensive reads in every engagement.",
            "pr_int_drill",
            S_INT_UNLOCK,
            vec![rlink(3)],
        ),
    ];
    let replies = vec![
        reply_node("[Unseal the Malachor V tactical memory echo]", "", vec![rlink(2)]),
        reply_node("[Intelligence 12+] Read the Mandalorian Wars tactical geometry and bind intellect directly to your combat stance.", "", vec![rlink(3)]),
        reply_node("[Meditation] Reconstruct Revan's tactical cadence and channel Intelligence into your strikes and defense.", "", vec![rlink(4)]),
        reply_node("[Step away from the Tactical Holoprojector]", "", vec![]),
    ];
    let starting = vec![link(0, S_INT_IS_DONE), rlink(1)];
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
    use crate::script::Runner;
    use crate::server::Server;
    use tsl_dialogue::model::res_text;
    use tsl_nwscript::nss::Definitions;

    fn make_runner(module_name: &str, int_score: u8) -> Runner {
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
        pc.object.max_hp = 120;
        pc.object.current_hp = 120;
        pc.stats.abilities = [12, 14, int_score, 12, 12, 12];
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
    fn tactical_holo_dialogue_is_voiced_and_unlocks_int_combat() {
        let dlg = build_tactical_holo_dlg();
        assert!(dlg.ok && dlg.stage == Stage::Done);
        for (i, e) in dlg.entries.iter().enumerate() {
            assert_eq!(e.no_vo, 0, "E{i} must be voiced");
            let vo = res_text(&e.sound);
            assert!(!vo.is_empty() && vo.len() <= 16);
            assert!(String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1).is_ascii());
        }
        assert!(GLOBAL_INT_COMBAT.len() <= 21);
        assert!(TPL_TACT_HOLO.len() <= 16);

        let mut r = make_runner("003ebo", 16);
        assert_eq!(ensure_module_spawns(&mut r), 1);
        assert!(!is_int_combat_unlocked(&r));
        assert_eq!(run_custom_dialogue_script(&mut r, S_INT_CHK_12, 0), Some(Some(1)));
        let _ = run_custom_dialogue_script(&mut r, S_INT_UNLOCK, 0);
        assert!(is_int_combat_unlocked(&r));
        assert_eq!(run_custom_dialogue_script(&mut r, S_INT_IS_DONE, 0), Some(Some(1)));
    }

    #[test]
    fn live_tactical_holo_spawns_grounded_in_106per_and_003ebo() {
        let game = std::path::PathBuf::from(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II");
        if !game.join("chitin.key").is_file() {
            return;
        }
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        for module in ["106per", "003ebo"] {
            let server = Server::load_module(&game, module).expect("load module");
            let mut runner = Runner::new(server, defs.clone());
            assert_eq!(ensure_module_spawns(&mut runner), 1);
            let id = find_placeable_by_tag(&runner, TAG_TACT_HOLO).expect("holo spawned");
            let area = runner.server.area.as_ref().unwrap();
            let pos = match area.get(ObjectId(id)) {
                Some(Thing::Placeable(p)) => p.object.position(),
                _ => panic!("not placeable"),
            };
            let pt = [pos[0], pos[1], pos[2] + 0.3];
            assert!(area.walkmesh.position_walkable(pt).unwrap_or(false), "{module} holo not walkable");
            let (wz, _) = area.walkmesh.compute_height(pt, true, None).unwrap();
            assert!((pos[2] - wz).abs() < 0.06, "{module}: z={} vs wok={wz}", pos[2]);
        }
    }
}
