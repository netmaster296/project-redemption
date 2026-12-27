//! Diagnostic & regression tests for Peragus `105per` holo-log cutscenes (`coordead.dlg` and
//! `admoff.dlg`) and `104per` Harbinger -> Kreia transition (`harbcs.dlg` -> `104kreia.dlg`).

use std::path::PathBuf;

use tsl_nwscript::commands::INVALID;
use tsl_nwscript::vm::Value;
use tsl_sim::area::Thing;
use tsl_sim::dialogue;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;

fn game_dir() -> Option<PathBuf> {
    let candidates = [
        std::env::var_os("TSL_GAME_DIR").map(PathBuf::from),
        std::env::var_os("REDEMPTION_GAME_DIR").map(PathBuf::from),
        option_env!("REDEMPTION_GAME_DIR").map(PathBuf::from),
        Some(PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II")),
    ];
    candidates.into_iter().flatten().find(|p| p.join("chitin.key").is_file())
}

fn spawn_creature(r: &mut Runner, template: &str, at: [f32; 3], facing: f32) -> u32 {
    let Answer::Push(loc) = r.engine_call(
        "Location",
        &[Value::Float(at[0]), Value::Float(at[1]), Value::Float(at[2]), Value::Float(facing)],
        INVALID,
    ) else {
        panic!("Location failed");
    };
    let Answer::Push(v) = r.engine_call(
        "CreateObject",
        &[Value::Int(1), Value::String(template.into()), loc[0].clone(), Value::Int(0)],
        INVALID,
    ) else {
        panic!("CreateObject({template}) failed");
    };
    match v.as_slice() {
        [Value::Object(o)] => *o,
        other => panic!("unexpected CreateObject return: {other:?}"),
    }
}

fn find_by_tag(r: &Runner, tag: &str) -> Option<u32> {
    r.server.area.as_ref()?.objects.iter().find_map(|(id, t)| {
        let obj_tag = String::from_utf8_lossy(&t.object().tag);
        obj_tag.eq_ignore_ascii_case(tag).then_some(id.0)
    })
}

fn load_module_with_pc(game: &std::path::Path, module: &str) -> (Runner, u32) {
    let server = Server::load_module(game, module).expect("load module");
    let defs = tsl_sim::script::definitions(game).expect("nwscript.nss");
    let mut r = Runner::new(server, defs);
    r.server.dialogue.gui_feed = Some(Default::default());
    r.server.dialogue.client.tracks_anims = true;
    let mut obs = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 1000, &mut obs);
    let pc = dialogue::player_creature(&r);
    let pc = if pc != INVALID && r.creature_of(pc).is_some() {
        pc
    } else {
        let entry = r.server.module.entry_position;
        let id = spawn_creature(&mut r, "p_atton", entry, 0.0);
        if let Some(area) = r.server.area.as_mut()
            && let Some(Thing::Creature(c)) = area.objects.get_mut(&tsl_world::ObjectId(id))
        {
            c.data.stats.is_pc = 1;
            c.data.party_member = 1;
            c.data.stats.faction = 0;
        }
        r.server.party.creatures = vec![id];
        r.server.party.client_slots = vec![id];
        id
    };
    r.server.dialogue.client_known_below = u32::MAX / 2;
    (r, pc)
}

#[test]
fn diag_105per_coordead_holo_droids_shoot_and_clean_up() {
    let Some(game) = game_dir() else { return };
    let (mut r, pc) = load_module_with_pc(&game, "105per");
    let mut obs = Lenient::new(&r.scripts.defs);

    r.run_script(b"a_coortadlgfire", pc, &mut obs);
    let coorta_fake = find_by_tag(&r, "CoortaFake").expect("CoortaFake");
    let began = dialogue::begin(&mut r, &mut obs, coorta_fake, "coordead", pc);
    eprintln!("coordead began={began} running={:?}", dialogue::running(&r));

    let mut step_n = 0;
    let mut cur_entry = u32::MAX;
    let mut entry_age = 0u32;
    let mut saw_e15 = false;
    let mut e15_combat_shots = 0u32;
    let mut coorta_damaged_anim = false;
    let mut thug1_damaged_anim = false;
    let mut thug2_damaged_anim = false;
    let mut saw_e16 = false;

    while step_n < 450 {
        step_n += 1;
        entry_age += 1;
        r.frame(100_000, &mut obs);
        dialogue::update(&mut r, &mut obs);
        // Fast-forward early dialog lines E[0..13] and post-massacre E[16..17] so we trace E[14..15] AND dialog end rapidly.
        if (cur_entry < 14 && entry_age >= 3) || (cur_entry >= 16 && entry_age >= 15) {
            if let Some(owner) = dialogue::running(&r) {
                dialogue::skip(&mut r, owner);
            }
        }
        let arrivals = r.server.dialogue.take_gui_arrivals();
        for a in arrivals {
            match a {
                dialogue::GuiArrival::Entry { entry, gui, .. } => {
                    cur_entry = entry;
                    entry_age = 0;
                    let txt = String::from_utf8_lossy(&gui.text);
                    eprintln!(
                        "  [t={:.1}s] ENTRY E[{entry}] spk={:#x} cam={} ang={} wf={} vid={} txt={:?}",
                        step_n as f32 * 0.1,
                        gui.speaker,
                        gui.camera_id,
                        gui.angle,
                        gui.wait_flags,
                        gui.video_effect as i32,
                        &txt[..txt.len().min(60)]
                    );
                    if entry == 15 {
                        saw_e15 = true;
                    }
                    if entry == 16 {
                        saw_e16 = true;
                        // Print state at the moment E[16] ("Coorta? Coorta, are you dead yet?") begins!
                        if let Some(area) = r.server.area.as_ref() {
                            for (id, t) in &area.objects {
                                if let Thing::Creature(c) = t {
                                    let tag = String::from_utf8_lossy(&c.data.object.tag);
                                    if matches!(tag.to_ascii_lowercase().as_str(), "holodroid" | "coorta" | "coortathug1" | "coortathug2") {
                                        eprintln!(
                                            "    @E16 {tag} {:#x} fac={} hp={} anim={:#x} pos={:?}",
                                            id.0,
                                            c.data.stats.faction,
                                            c.data.object.current_hp,
                                            c.data.object.animation,
                                            c.data.object.position()
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                dialogue::GuiArrival::Replies { gui, .. } => {
                    let running_now = dialogue::running(&r);
                    let idx = gui.rows.first().map_or(-1, |row| row.link);
                    eprintln!(
                        "  [t={:.1}s] REPLIES count={} link={idx} running={running_now:?}",
                        step_n as f32 * 0.1,
                        gui.rows.len()
                    );
                    if let Some(owner) = running_now {
                        let _ = dialogue::reply(&mut r, &mut obs, owner, dialogue::PLAYER, idx as u32);
                    }
                }
                _ => {}
            }
        }
        if saw_e15 && !saw_e16 {
            if let Some(area) = r.server.area.as_ref() {
                for (id, t) in &area.objects {
                    if let Thing::Creature(c) = t {
                        let tag = String::from_utf8_lossy(&c.data.object.tag);
                        if tag.eq_ignore_ascii_case("HoloDroid") {
                            let head = r.server.state(id.0).and_then(|s| s.actions.nodes.front()).map(|n| n.kind);
                            let round_act = c.data.combat_round.get(0xa84, 4);
                            let round_actions = c.data.combat_round.actions.len();
                            if round_act != 0 || round_actions > 0 || head == Some(0x0c) || head == Some(0x3f) {
                                e15_combat_shots += 1;
                            }
                            if step_n % 5 == 0 {
                                eprintln!(
                                    "    [t={:.1}s] droid {:#x} fac={} ai={:?} pos={:?} head={head:?} r_act={round_act} r_q={round_actions} anim={:#x} eq={}",
                                    step_n as f32 * 0.1,
                                    id.0,
                                    c.data.stats.faction,
                                    r.server.ai.levels.get(&id.0),
                                    c.data.object.position(),
                                    c.data.object.animation,
                                    c.data.equipment.len()
                                );
                            }
                        } else if tag.eq_ignore_ascii_case("Coorta")
                            || tag.eq_ignore_ascii_case("CoortaThug1")
                            || tag.eq_ignore_ascii_case("CoortaThug2")
                        {
                            let anim = r.server.state(id.0).map_or(c.data.object.animation, |s| s.motion.animation);
                            let fac = c.data.stats.faction;
                            let hp = c.data.object.current_hp;
                            if tag.eq_ignore_ascii_case("Coorta") && anim == 0x27ac && fac == 5 {
                                coorta_damaged_anim = true;
                            }
                            if tag.eq_ignore_ascii_case("CoortaThug1") && anim == 0x27ac && fac == 5 {
                                thug1_damaged_anim = true;
                            }
                            if tag.eq_ignore_ascii_case("CoortaThug2") && anim == 0x27ac && fac == 5 {
                                thug2_damaged_anim = true;
                            }
                            if step_n % 5 == 0 {
                                eprintln!(
                                    "    [t={:.1}s] victim {tag} {:#x} fac={} hp={} anim={:#x} effects={}",
                                    step_n as f32 * 0.1,
                                    id.0,
                                    fac,
                                    hp,
                                    anim,
                                    c.data.effects.len()
                                );
                            }
                        }
                    }
                }
            }
        }
        if saw_e16 && dialogue::running(&r).is_none() {
            for _ in 0..30 {
                r.frame(100_000, &mut obs);
            }
            break;
        }
    }

    let mut remaining_droids = 0;
    let mut remaining_coorta = 0;
    if let Some(area) = r.server.area.as_ref() {
        for (id, t) in &area.objects {
            if let Thing::Creature(c) = t {
                let tag = String::from_utf8_lossy(&c.data.object.tag);
                if tag.eq_ignore_ascii_case("HoloDroid") {
                    remaining_droids += 1;
                    eprintln!("  REMAINING HoloDroid {:#x} at {:?} head={:?}", id.0, c.data.object.position(), r.server.state(id.0).and_then(|s| s.actions.nodes.front()).map(|n| n.kind));
                } else if tag.eq_ignore_ascii_case("Coorta")
                    || tag.eq_ignore_ascii_case("CoortaThug1")
                    || tag.eq_ignore_ascii_case("CoortaThug2")
                {
                    remaining_coorta += 1;
                    eprintln!("  REMAINING {tag} {:#x}", id.0);
                }
            }
        }
    }
    eprintln!(
        "SUMMARY coordead: saw_e15={saw_e15} saw_e16={saw_e16} combat_ticks={e15_combat_shots} dead_anim=({coorta_damaged_anim},{thug1_damaged_anim},{thug2_damaged_anim}) remaining_droids={remaining_droids} remaining_coorta={remaining_coorta}"
    );
    assert!(saw_e15 && saw_e16, "coordead must play through E[15] massacre and E[16]");
    assert!(e15_combat_shots > 0, "Mk2 mining droids must fire during E[15]");
    assert!(coorta_damaged_anim && thug1_damaged_anim && thug2_damaged_anim, "Coorta and both thugs must fall dead (0x27ac) before E[16]");
    assert_eq!(remaining_droids, 0, "all 3 HoloDroids must be destroyed when coordead ends");
    assert_eq!(remaining_coorta, 0, "Coorta and thugs must be destroyed when coordead ends");
}

#[test]
fn diag_105per_admoff_gas_and_camera_pan() {
    let Some(game) = game_dir() else { return };
    let (mut r, pc) = load_module_with_pc(&game, "105per");
    let mut obs = Lenient::new(&r.scripts.defs);

    r.engine_call("SetGlobalNumber", &[Value::String("000_Holo_Log".into()), Value::Int(2)], pc);
    // Spawn AdmOff & MedOff at WP_ADM_SPAWN & WP_MED_SPAWN as a_createholo(1) does
    let wp_adm = find_by_tag(&r, "WP_ADM_SPAWN").expect("WP_ADM_SPAWN");
    let wp_med = find_by_tag(&r, "WP_MED_SPAWN").expect("WP_MED_SPAWN");
    let pos_adm = r.server.area.as_ref().unwrap().get(tsl_world::ObjectId(wp_adm)).unwrap().object().position();
    let pos_med = r.server.area.as_ref().unwrap().get(tsl_world::ObjectId(wp_med)).unwrap().object().position();
    let adm = spawn_creature(&mut r, "n_admoff", pos_adm, 0.0);
    let _med = spawn_creature(&mut r, "n_minefirst003", pos_med, 0.0);

    let began = dialogue::begin(&mut r, &mut obs, adm, "admoff", pc);
    eprintln!("admoff began={began} running={:?}", dialogue::running(&r));

    let mut e6_wait_ticks = 0;
    let mut saw_e6 = false;
    let mut saw_gas_vent = false;
    let mut saw_choke = std::collections::BTreeSet::new();
    let mut saw_dead = std::collections::BTreeSet::new();
    let mut cur_e = u32::MAX;
    let mut age = 0u32;
    for step_n in 1..=350 {
        age += 1;
        r.frame(100_000, &mut obs);
        dialogue::update(&mut r, &mut obs);
        if cur_e < 5 && age >= 3 {
            if let Some(owner) = dialogue::running(&r) {
                dialogue::skip(&mut r, owner);
            }
        }
        let arrivals = r.server.dialogue.take_gui_arrivals();
        for a in arrivals {
            match a {
                dialogue::GuiArrival::Entry { entry, gui, .. } => {
                    cur_e = entry;
                    age = 0;
                    let txt = String::from_utf8_lossy(&gui.text);
                    eprintln!(
                        "  [t={:.1}s] ADMOFF E[{entry}] anim={} wf={} vid={} txt={:?}",
                        step_n as f32 * 0.1,
                        gui.animation,
                        gui.wait_flags,
                        gui.video_effect as i32,
                        &txt[..txt.len().min(55)]
                    );
                    if entry == 6 {
                        saw_e6 = true;
                        r.server.cutscene.camera_animated = true;
                    }
                }
                dialogue::GuiArrival::Replies { gui, .. } => {
                    let idx = gui.rows.first().map_or(-1, |row| row.link);
                    eprintln!(
                        "  [t={:.1}s] ADMOFF REPLIES count={} link={idx} (saw_e6={saw_e6}, e6_wait_ticks={e6_wait_ticks})",
                        step_n as f32 * 0.1,
                        gui.rows.len()
                    );
                    if let Some(owner) = dialogue::running(&r) {
                        let _ = dialogue::reply(&mut r, &mut obs, owner, dialogue::PLAYER, idx as u32);
                    }
                }
                _ => {}
            }
        }
        if cur_e >= 5 && let Some(area) = r.server.area.as_ref() {
            for (id, t) in &area.objects {
                let tag = String::from_utf8_lossy(&t.object().tag).to_ascii_lowercase();
                if tag == "poisongascs" {
                    saw_gas_vent = true;
                }
                if let Thing::Creature(c) = t
                    && (tag.starts_with("minegas") || tag == "admoff")
                {
                    let anim = r.server.state(id.0).map_or(c.data.object.animation, |s| s.motion.animation);
                    if anim == 0x27a6 {
                        saw_choke.insert(tag.clone());
                    }
                    if anim == 0x27ac {
                        saw_dead.insert(tag);
                    }
                }
            }
        }
        if saw_e6 {
            e6_wait_ticks += 1;
            if e6_wait_ticks == 134 {
                r.server.cutscene.camera_animated = false;
            }
            if e6_wait_ticks % 20 == 0 {
                if let Some(area) = r.server.area.as_ref() {
                    let mut miners = Vec::new();
                    for (id, t) in &area.objects {
                        if let Thing::Creature(c) = t {
                            let tag = String::from_utf8_lossy(&c.data.object.tag);
                            let low = tag.to_ascii_lowercase();
                            if low.starts_with("minegas") || low == "admoff" {
                                let anim = r.server.state(id.0).map_or(c.data.object.animation, |s| s.motion.animation);
                                miners.push(format!("{tag}:anim={anim:#x}"));
                            }
                        }
                    }
                    eprintln!("    [e6 t={:.1}s] miners={miners:?}", e6_wait_ticks as f32 * 0.1);
                }
            }
        }
        if saw_e6 && e6_wait_ticks > 135 {
            break;
        }
    }
    eprintln!("SUMMARY admoff: saw_e6={saw_e6} e6_wait_ticks={e6_wait_ticks} gas_vent={saw_gas_vent} choked={saw_choke:?} dead={saw_dead:?}");
    assert!(saw_e6 && e6_wait_ticks >= 134, "admoff E[6] must hold for the full 105percam dormitory pan");
    assert!(saw_gas_vent, "PoisonGasCS vent placeable must spawn during E[5]");
    assert!(saw_dead.len() >= 5, "AdmOff and MineGas1..5 must choke and drop dead during the gas pan: choked={saw_choke:?} dead={saw_dead:?}");
}

#[test]
fn diag_104per_harbcs_to_104kreia_video_effect() {
    let Some(game) = game_dir() else { return };
    let (mut r, pc) = load_module_with_pc(&game, "104per");
    let mut obs = Lenient::new(&r.scripts.defs);

    let kreia = find_by_tag(&r, "104Kreia").expect("104Kreia");
    let kpos = r.server.area.as_ref().unwrap().get(tsl_world::ObjectId(kreia)).unwrap().object().position();
    let k_always = r.creature_of(kreia).is_some_and(|c| c.data.force_always_update != 0);
    let cam12 = r.server.cutscene.cameras.iter().find(|c| c.id == 12).expect("104per CAM 12");
    eprintln!("104Kreia pos={kpos:?} force_always_update={k_always} cam12={cam12:?}");
    assert!(k_always, "104Kreia must set force_always_update so render client spawns her at 300m distance");
    assert!(
        (5.0..=11.0).contains(&kpos[0]) && (34.0..=43.0).contains(&kpos[1]) && (8.5..=10.5).contains(&kpos[2]),
        "104Kreia must be in Peragus Medbay Morgue (104PERd), got {kpos:?}"
    );
    assert!(
        (5.0..=11.0).contains(&cam12.position[0])
            && (34.0..=43.0).contains(&cam12.position[1])
            && (8.5..=10.5).contains(&cam12.position[2]),
        "104per CAM 12 must be in Peragus Medbay Morgue (104PERd), got {:?}",
        cam12.position
    );

    let began = dialogue::begin(&mut r, &mut obs, kreia, "104kreia", pc);
    eprintln!("104kreia began={began} running={:?}", dialogue::running(&r));
    assert_ne!(began, 0, "104kreia dialogue must start");
    let mut saw_e0_clair = false;
    let mut saw_e1_clair = false;
    for step_n in 1..=120 {
        r.frame(100_000, &mut obs);
        dialogue::update(&mut r, &mut obs);
        for a in r.server.dialogue.take_gui_arrivals() {
            match a {
                dialogue::GuiArrival::Entry { entry, gui, .. } => {
                    let txt = String::from_utf8_lossy(&gui.text);
                    eprintln!(
                        "  [t={:.1}s] 104KREIA E[{entry}] spk={:#x} cam={} ang={} wf={} vid={} fade={} txt={:?}",
                        step_n as f32 * 0.1,
                        gui.speaker,
                        gui.camera_id,
                        gui.angle,
                        gui.wait_flags,
                        gui.video_effect as i32,
                        gui.fade_type,
                        txt
                    );
                    if entry == 0 && gui.camera_id == 12 && gui.video_effect == 3 {
                        saw_e0_clair = true;
                    }
                    if entry == 1 && gui.camera_id == 12 && gui.video_effect == 3 {
                        saw_e1_clair = true;
                    }
                }
                dialogue::GuiArrival::Replies { gui, .. } => {
                    let idx = gui.rows.first().map_or(-1, |row| row.link);
                    eprintln!("  [t={:.1}s] 104KREIA REPLIES count={} link={idx}", step_n as f32 * 0.1, gui.rows.len());
                    if let Some(owner) = dialogue::running(&r) {
                        let _ = dialogue::reply(&mut r, &mut obs, owner, dialogue::PLAYER, idx as u32);
                    }
                }
                other => {
                    eprintln!("  [t={:.1}s] 104KREIA OTHER: {other:?}", step_n as f32 * 0.1);
                }
            }
        }
        if dialogue::running(&r).is_none() {
            break;
        }
    }
    assert!(saw_e0_clair && saw_e1_clair, "104kreia E[0] & E[1] ('He has come.') must use CAM 12 with Clairvoyance video_effect=3");
}
