//! Live regression & diagnostic tests for Telos playtest fixes:
//! - #12 CreateObject(OBJECT_TYPE_WAYPOINT, "g_lastlocal") & return to K_LAST_LOCATION
//! - #23 Sullustan reward (`202tel/sullust.dlg` `a_givecredits`) credits & summary popup
//! - #24 Doton Het & Telos Cantina NPCs not showing false injured pose

use std::path::PathBuf;

use tsl_formats::save::PartyTable;
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_sim::area::Thing;
use tsl_sim::dialogue;
use tsl_sim::script::{Lenient, Quiet, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn game() -> Option<PathBuf> {
    let candidates = [
        std::env::var_os("TSL_GAME_DIR").map(PathBuf::from),
        option_env!("REDEMPTION_GAME_DIR").map(PathBuf::from),
        Some(PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II")),
        Some(PathBuf::from(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II")),
    ];
    candidates
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").exists())
}

fn empty_party_table() -> PartyTable {
    PartyTable {
        pc_name: "Exile".to_string(),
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
    }
}

#[test]
fn diag_207tel_doton_and_202tel_sullustan_and_waypoint() {
    let Some(game) = game() else {
        println!("skipping: no KOTOR II install found");
        return;
    };
    let defs = tsl_sim::script::definitions(&game).expect("defs");

    // 1. Inspect 207tel Doton Het at PC level 8 (typical Citadel Station level).
    {
        let mut server = Server::load_module(&game, "207tel").expect("207tel");
        server.globals.set(b"G_PC_LEVEL", globals::Kind::Number, 8);
        let mut r = Runner::new(server, defs.clone());
        let mut lenient = Lenient::new(&r.scripts.defs);
        tsl_sim::load::run_load(&mut r, 0, &mut lenient);
        for _ in 0..10 {
            r.frame(33_333, &mut lenient);
        }
        let ids: Vec<u32> = r
            .server
            .area
            .as_ref()
            .unwrap()
            .objects
            .iter()
            .filter_map(|(&id, t)| matches!(t, Thing::Creature(_)).then_some(id.0))
            .collect();
        for id in ids {
            let (tag, cur_hp, max_hp, bonus_hp, mult, pc_lvl, anim, motion_anim, amb) = {
                let c = r.creature_of(id).unwrap();
                let st = r.server.state(id);
                (
                    String::from_utf8_lossy(&c.data.object.tag).into_owned(),
                    c.data.object.current_hp as i16,
                    c.data.object.max_hp as i16,
                    c.data.object.bonus_hp as i16,
                    c.data.multiplier_set,
                    c.data.pc_level_at_spawn,
                    c.data.object.animation,
                    st.map_or(0, |s| s.motion.animation),
                    c.data.ambient_animation,
                )
            };
            let v_max = tsl_sim::combat::with_view(&mut r, &mut Quiet, |v| {
                tsl_rules::creature::max_hit_points_virtual(v, ObjectId(id), true)
            });
            let inj = r.creature_injured(id, &mut lenient);
            if tag.eq_ignore_ascii_case("doton") || inj {
                println!(
                    "207TEL NPC {tag:18} id={id:#x} cur={cur_hp} max={max_hp} bonus={bonus_hp} vmax={v_max:?} mult={mult} pc_lvl={pc_lvl} inj={inj} anim={anim:#x} mot={motion_anim:#x} amb={amb}"
                );
            }
            assert!(!inj, "healthy 207tel NPC {tag} must NOT be injured on load (cur={cur_hp}, max={max_hp}, vmax={v_max:?})");
        }
    }

    // 2. Inspect 202tel Sullustan reward (`sullust.dlg` LIVE conversation E0 -> R8 -> E5 -> R10 `a_givecredits 100`)
    {
        let mut server = Server::load_module(&game, "202tel").expect("202tel");
        server.party.table = Some(empty_party_table());
        let pc_id = server.ids.allocate(true);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.stats.is_pc = 1;
        pc.party_member = 1;
        pc.object.current_hp = 50;
        pc.object.max_hp = 50;
        server.party.creatures.push(pc_id.0);
        server.party.npcs.push(-1);
        server.register_creature(pc, None);

        let mut r = Runner::new(server, defs.clone());
        let mut lenient = Lenient::new(&r.scripts.defs);
        tsl_sim::load::run_load(&mut r, 0, &mut lenient);
        let sull_id = r
            .server
            .area
            .as_ref()
            .unwrap()
            .objects
            .iter()
            .find_map(|(&id, t)| match t {
                Thing::Creature(c) if c.data.object.tag.eq_ignore_ascii_case(b"sullustan") => Some(id.0),
                _ => None,
            })
            .expect("sullustan in 202tel");
        // Set local boolean 37 on Sullustan (mercs defeated) so sullust.dlg starts at E0 ("Oh, thank you!").
        r.server.state_mut(sull_id).locals[0] |= 1 << (37 - 32); // verify local bool API via engine_call
        let _ = r.engine_call(
            "SetLocalBoolean",
            &[Value::Object(sull_id), Value::Int(37), Value::Int(1)],
            sull_id,
        );
        let before_cr = r.server.party.table.as_ref().unwrap().credits;
        assert!(dialogue::talk(&mut r, &mut lenient, pc_id.0, sull_id, "sullust", true), "start sullust.dlg");
        dialogue::advance(&mut r, &mut lenient, true, 30_000);
        let v0 = dialogue::view(&mut r).expect("E0 view");
        println!("SULLUST E{:?}: replies={:?}", v0.entry, v0.replies);
        // Pick "I assume there's some sort of reward for this?" (R8)
        let r_reward = v0
            .replies
            .iter()
            .find(|(_, _, txt, active)| *active && txt.to_ascii_lowercase().contains("reward"))
            .expect("reward reply")
            .0;
        dialogue::reply(&mut r, &mut lenient, sull_id, dialogue::PLAYER, r_reward);
        dialogue::advance(&mut r, &mut lenient, true, 30_000);
        let v1 = dialogue::view(&mut r).expect("E5 view");
        println!("SULLUST E{:?}: replies={:?}", v1.entry, v1.replies);
        // Pick "Thank you." (R10 -> runs `a_givecredits(100)`)
        let r_thanks = v1
            .replies
            .iter()
            .find(|(_, _, txt, active)| *active && txt.to_ascii_lowercase().contains("thank you"))
            .expect("thank you reply")
            .0;
        dialogue::reply(&mut r, &mut lenient, sull_id, dialogue::PLAYER, r_thanks);
        dialogue::advance(&mut r, &mut lenient, true, 30_000);
        let after_cr = r.server.party.table.as_ref().unwrap().credits;
        println!(
            "SULLUSTAN LIVE DLG: before={before_cr} after={after_cr} delta={} summary={:?} notes={:?}",
            after_cr - before_cr,
            r.server.summary_events,
            r.server.dialogue.notes
        );
        assert_eq!(after_cr - before_cr, 100, "Sullustan R10 'Thank you.' must award 100 party credits!");
        assert!(
            r.server.summary_events.contains(&(1, 100)),
            "Sullustan R10 must push CREDITS(100) summary popup!"
        );
    }

    // 3. Test CreateObject(OBJECT_TYPE_WAYPOINT, "g_lastlocal", loc) + K_LAST_LOCATION return!
    {
        let mut server = Server::load_module(&game, "203tel").expect("203tel");
        server.party.table = Some(empty_party_table());
        let pc_id = server.ids.allocate(true);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.stats.is_pc = 1;
        pc.party_member = 1;
        pc.object.current_hp = 50;
        pc.object.max_hp = 50;
        let outside = [55.8f32, -15.9, 0.0];
        pc.object.set_position(outside.map(f32::to_bits), false);
        server.party.creatures.push(pc_id.0);
        server.party.npcs.push(-1);
        server.register_creature(pc, None);

        let mut r = Runner::new(server, defs);
        let loc_h = r.new_engine(tsl_sim::script::Engine::Location {
            position: outside,
            orientation: [1.0, 0.0, 0.0],
        });
        let args = [
            Value::Int(tsl_sim::create::OBJECT_TYPE_WAYPOINT),
            Value::String("g_lastlocal".to_string()),
            Value::Engine(tsl_sim::script::ENGINE_LOCATION, loc_h),
            Value::Int(0),
        ];
        let wp_id = match r.engine_call("CreateObject", &args, pc_id.0) {
            tsl_sim::script::Answer::Push(v) => match v.first() {
                Some(Value::Object(id)) => *id,
                other => panic!("unexpected CreateObject return: {other:?}"),
            },
            other => panic!("CreateObject(WAYPOINT) failed: {other:?}"),
        };
        assert_ne!(wp_id, tsl_nwscript::commands::INVALID);
        r.server.enter_module_without_save("853nih", None).expect("enter 853nih");
        r.server
            .enter_module_without_save("203tel", Some(b"K_LAST_LOCATION"))
            .expect("return 203tel");
        let ret_pc = r.server.party.creatures[0];
        let ret_pos = r.creature_of(ret_pc).unwrap().data.object.position();
        println!("203TEL K_LAST_LOCATION return pos: {ret_pos:?} (expected near {outside:?})");
        let dist = ((ret_pos[0] - outside[0]).powi(2) + (ret_pos[1] - outside[1]).powi(2)).sqrt();
        assert!(
            dist < 2.5,
            "returning from 853nih must land at K_LAST_LOCATION near {outside:?}, got {ret_pos:?} (dist={dist:.2})"
        );
    }

    // 4. Test Visas Marr Ravager (851nih) Undivided Purple Meditation vs vanilla LS/DS preservation!
    {
        let mut server = Server::load_module(&game, "851nih").expect("851nih");
        server.party.table = Some(empty_party_table());
        let pc_id = server.ids.allocate(true);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.stats.is_pc = 1;
        pc.party_member = 1;
        pc.stats.good_evil = 50;
        server.party.creatures.push(pc_id.0);
        server.party.npcs.push(-1);
        server.register_creature(pc, None);

        let mut r = Runner::new(server, tsl_sim::script::definitions(&game).unwrap());
        // Pure neutral (0 Undivided pts): vanilla 851medit untouched!
        let vanilla = dialogue::load(&r, "851medit").expect("vanilla 851medit");
        assert!(
            !vanilla.entries.iter().any(|e| {
                e.text
                    .as_ref()
                    .and_then(|t| t.strings.first())
                    .is_some_and(|(_, b)| String::from_utf8_lossy(b).contains("surrender my will to the Force"))
            }),
            "vanilla LS/DS 851medit must stay untouched when not Undivided"
        );
        // Undivided path (PR_UNDIVIDED_PTS = 2): 851medit gets Visas Purple meditation & exact words!
        tsl_sim::undivided::set_global(&mut r.server, tsl_sim::phase_a::GLOBAL_UNDIVIDED_PTS, 2);
        let purple = dialogue::load(&r, "851medit").expect("undivided 851medit");
        assert!(
            purple.entries.iter().any(|e| {
                e.text
                    .as_ref()
                    .and_then(|t| t.strings.first())
                    .is_some_and(|(_, b)| {
                        String::from_utf8_lossy(b)
                            .contains("Whether I do or not is irrelevant; the Force had willed it to be so, and I surrender my will to the Force.")
                    })
            }),
            "Undivided 851medit must contain Jack's exact Visas serenity line"
        );
        // Fire pr_vis_und_fx -> sets purple smoke emitter tint on room 851nih46!
        tsl_sim::undivided::run_custom_dialogue_script(&mut r, "pr_vis_und_fx", pc_id.0);
        assert_eq!(
            r.server.cutscene.room_emitter_tint,
            Some(("851nih46".to_string(), tsl_sim::undivided::VISAS_PURPLE_SMOKE_RGB))
        );
        // Fire pr_vis_und_end -> clears tint cleanly and awards +50 Max FP!
        tsl_sim::undivided::run_custom_dialogue_script(&mut r, "pr_vis_und_end", pc_id.0);
        assert_eq!(r.server.cutscene.room_emitter_tint, None);
        assert!(r.server.summary_events.contains(&(0xb, 50)));
    }
}

#[test]
fn swoop_paddocks_and_quicksave_bith_dancer_animations() {
    let Some(game) = game() else {
        return;
    };
    let defs = tsl_sim::script::definitions(&game).expect("nwscript defs");

    // 1. All 3 Swoop Track Paddocks (`211tel`, `371nar`, `510ond`):
    //    - Open as walkable on-foot hubs (`has_mini_game == 0`)
    //    - Spawn walkable paddock floor + Ebon Hawk swoop bike + unique alien mechanic + alien merchant + alien marshal + 3 alien spectators
    //    - Every spawned alien & prop is grounded on walkable floor!
    //    - Telos mechanic Vekk-To (Quarren 537) notes the custom KOTOR I Taris accelerator from eight years ago!
    for (module, expected_mech_app, expected_mech_dlg) in [
        ("211tel", 537u16, "pr_mech_tel"),
        ("371nar", 464u16, "pr_mech_nar"),
        ("510ond", 72u16, "pr_mech_ond"),
    ] {
        let server = Server::load_module(&game, module).expect(module);
        assert_eq!(
            server.area_header.has_mini_game, 0,
            "{module} must open on-foot as a walkable Alien Swoop Paddock"
        );
        let mut r = Runner::new(server, defs.clone());
        let spawned = tsl_sim::phase_d::ensure_module_spawns(&mut r);
        assert!(spawned >= 10, "{module}: expected paddock deck + bike + kiosk + exit + 6 aliens, got {spawned}");

        let area = r.server.area.as_ref().unwrap();
        let mech = area
            .objects
            .values()
            .find_map(|t| match t {
                Thing::Creature(c) if c.data.object.tag.eq_ignore_ascii_case(b"pr_swp_mech") => Some(&c.data),
                _ => None,
            })
            .expect("unique planetary swoop mechanic");
        assert_eq!(mech.stats.appearance_type, expected_mech_app, "{module} mechanic alien appearance");

        let dlg = dialogue::load(&r, expected_mech_dlg).expect("mechanic dlg");
        let intro = String::from_utf8_lossy(&dlg.entries[0].text.as_ref().unwrap().strings[0].1);
        assert!(
            intro.contains("Taris") && intro.contains("eight years ago"),
            "{module} mechanic must mention custom Taris accelerator from eight years ago: {intro}"
        );

        let mut grounded = 0usize;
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
            assert!(
                area.walkmesh.position_walkable(pt).unwrap_or(false),
                "{module}/{tag} at {pos:?} is NOT walkable!"
            );
            grounded += 1;
        }
        assert!(grounded >= 10, "{module}: expected >=10 grounded paddock entities, got {grounded}");
    }

    // 2. Live Saved-Game Bith Musician & Twi'lek Dancer & Seated Bar Patron Animation Restoration!
    let local_app = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    if let Some(qs) = local_app.map(|p| p.join("ProjectRedemption").join("saves").join("000000 - QUICKSAVE"))
        && qs.join("SAVEGAME.sav").is_file()
    {
        let server = Server::load_save(&game, &qs).expect("load 000000 - QUICKSAVE");
        if server.module.name.eq_ignore_ascii_case("207tel") {
            let mut r = Runner::new(server, defs);
            let mut lenient = Lenient::new(&r.scripts.defs);
            tsl_sim::load::run_load(&mut r, 400, &mut lenient);
            let area = r.server.area.as_ref().unwrap();
            let mut bith_active = 0usize;
            let mut dancer_active = 0usize;
            let mut seated_active = 0usize;
            for &oid in &area.list {
                let Some(c) = area.creature(oid) else { continue };
                let tag = String::from_utf8_lossy(&c.data.object.tag).to_ascii_lowercase();
                let anim = c.data.object.animation;
                let has_actions = r.server.state(oid.0).is_some_and(|st| !st.actions.nodes.is_empty());
                if tag.contains("bith") && (anim != 10000 || has_actions) {
                    bith_active += 1;
                }
                if tag.contains("musicroom") && (anim != 10000 || has_actions) {
                    dancer_active += 1;
                }
                if tag.starts_with("sitting") && matches!(anim, 0x28b9 | 0x28ba) {
                    seated_active += 1;
                }
            }
            println!(
                "QUICKSAVE 207tel restored animations: bith_active={bith_active}, dancer_active={dancer_active}, seated_active={seated_active}"
            );
            assert!(bith_active >= 3, "all 3 Bith musicians must resume playing after loading QUICKSAVE!");
            assert!(dancer_active >= 2, "both Twi'lek dancers must resume dancing after loading QUICKSAVE!");
            assert!(seated_active >= 2, "seated bar patrons must restore seated animation after loading QUICKSAVE!");
        }
    }
}
