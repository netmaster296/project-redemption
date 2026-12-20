//! What a save carries of the party and of the player.
//!
//! Probes first: each test writes the simulation's game with `Server::save_game` over `GameEnv::new_game`'s base, writes the
//! folder as the save screen does, and loads it into a second server (`Server::load_save`), as a second redemption process does.
//! Needs the install (skipped without it); writes only into a scratch folder.

use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_nwscript::commands::INVALID;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::script::{Answer, ENGINE_LOCATION, Engine, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;
use tsl_world::chargen::{Character, Rand, Tables};
use tsl_world::save::env::{GameEnv, WriteOptions};

fn game() -> Option<PathBuf> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    if !game.join("chitin.key").exists() {
        eprintln!("no install; skipped");
        return None;
    }
    Some(game)
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target").join("save-player-party-tests").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The character generation's quick character named "Meetra Surik" (as new_game_session.rs makes it).
fn bic(game: &Path) -> Vec<u8> {
    let res = tsl_sim::lifecycle::base_resources(game).unwrap();
    let t = Tables::load(|name| res.read(name, ResType(2017)).ok().flatten()).expect("the tables");
    let mut c = Character::class_selection(&t, &mut Rand(11)).remove(4);
    c.quick(&t);
    c.set_name(b"Meetra Surik").unwrap();
    c.bic(&t)
}

fn new_game(game: &Path, module: &str) -> (Runner, Lenient) {
    let defs = tsl_sim::script::definitions(game).unwrap();
    let mut r = Runner::new(Server::new_game(game, module, &bic(game), 0).expect("the new game starts"), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    (r, lenient)
}

fn call(r: &mut Runner, name: &str, args: &[Value]) -> Vec<Value> {
    match r.engine_call(name, args, INVALID) {
        Answer::Push(v) => v,
        other => panic!("{name}: {other:?}"),
    }
}

fn object(r: &mut Runner, name: &str, args: &[Value]) -> u32 {
    match call(r, name, args).as_slice() {
        [Value::Object(o)] => *o,
        other => panic!("{name}: {other:?}"),
    }
}

fn location(r: &mut Runner, position: [f32; 3]) -> Value {
    let h = r.new_engine(Engine::Location { position, orientation: [1.0, 0.0, 0.0] });
    Value::Engine(ENGINE_LOCATION, h)
}

fn int(r: &mut Runner, name: &str, args: &[Value]) -> i32 {
    match call(r, name, args).as_slice() {
        [Value::Int(i)] => *i,
        other => panic!("{name}: {other:?}"),
    }
}

fn player(server: &Server) -> &tsl_world::Creature {
    let pc = server.party.controlled_creature();
    &server.area.as_ref().unwrap().creature(ObjectId(pc)).expect("the player is in the area").data
}

fn name(c: &tsl_world::Creature) -> Vec<u8> {
    c.stats.first_name.strings.first().map(|s| s.1.clone()).unwrap_or_default()
}

/// The server's game written into a slot of a scratch folder and read by a second server, as a second process does.
fn save_and_load(game: &Path, server: &Server, folder: &str) -> (Server, PathBuf) {
    let env = GameEnv::open(game).unwrap();
    let mut saved = env.new_game();
    server.save_game(&mut saved, &env.res, &env.talk, Some(1)).expect("saves");
    let out = scratch(folder).join("000004 - Game3");
    let module = server.module.name.to_ascii_lowercase();
    let nfo = tsl_world::save::game::Nfo { last_module: module.clone().into_bytes(), pc_name: b"Meetra Surik".to_vec(), area_name: module.into_bytes(), played: 1, ..Default::default() };
    let options = WriteOptions { name: Some(folder.as_bytes().to_vec()), number: Some(4), overwrite: true, nfo: Some(nfo), ..WriteOptions::default() };
    env.write(&mut saved, &out, &options).expect("written");
    let second = Server::load_save(game, &out).expect("the written save loads");
    (second, out)
}

/// The maximum hit points the rules give a creature (what the character screen and the HUD read).
fn max_hp(server: &Server, c: &tsl_world::Creature) -> (i16, i16) {
    let values = c.rules_values(&server.rules);
    let max = values.value("MaxHitPoints").map_or(-1, |v| v as u16 as i16);
    (c.object.current_hp as u16 as i16, max)
}

/// The equipped and carried items' tags of a creature, as a sorted list.
fn item_tags(c: &tsl_world::Creature) -> Vec<Vec<u8>> {
    let mut tags: Vec<Vec<u8>> = c.equipment.iter().map(|e| e.1.object.tag.clone()).chain(c.inventory.iter().map(|i| i.object.tag.clone())).collect();
    tags.sort();
    tags
}

/// FAULT 3. The new game's player is made from the character file, whose level-up records (LvlStatList) give the maximum hit
/// points a player character has while it plays its own character. SaveClassInfo
/// writes those records while the table's is -1; the simulation's first save had no struct to carry them from and wrote
/// none, so the second server worked the maximum out from the classes alone: 36 became 28 (the viewer's 32 became 26).
#[test]
fn the_new_games_exile_has_the_same_hit_points_after_a_save_and_a_load() {
    let Some(game) = game() else { return };
    let (r, _) = new_game(&game, "201TEL");
    let before = max_hp(&r.server, player(&r.server));
    assert!(before.1 > 0, "the new game's player has hit points: {before:?}");
    assert_eq!(before.0, before.1, "a new game starts at full health");
    let (second, out) = save_and_load(&game, &r.server, "new-game-hp");
    assert_eq!(max_hp(&second, player(&second)), before, "the player's current and maximum hit points across a save and a load");
    let (f1, f2) = (player(&r.server).stats.rules.current_force_points, player(&second).stats.rules.current_force_points);
    assert_eq!(f1, f2, "the Force points too");
    // The file holds the records the maximum comes from.
    let ifo = std::fs::read(out.join("SAVEGAME.sav")).unwrap();
    assert!(ifo.windows(11).any(|w| w == b"LvlStatList"), "the saved player has its level-up records");
}

/// The 6 of 30: the lane that played T3-M4 saw its vitality 30 become 6 after a save and a load. The rules the save asked
/// (`rules_values`) still had the party table's at -1 from before SwitchPlayerCharacter(8), so the played NPC's maximum
/// hit points - a player character's follow its level-up records only while is -1 - could not be worked out, and the
/// current and maximum points were written as zeros.
#[test]
fn a_save_made_while_t3m4_is_played_loads_as_t3m4_with_his_hit_points() {
    let Some(game) = game() else { return };
    let (mut r, _) = new_game(&game, "201TEL");
    assert_eq!(int(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(8), Value::String("p_t3m4".into())]), 1);
    assert_eq!(int(&mut r, "SwitchPlayerCharacter", &[Value::Int(8)]), 1);
    assert_eq!(r.server.rules.played_npc, 8, "the rules read whenever they are asked");
    let before = max_hp(&r.server, player(&r.server));
    assert!(before.1 > 0 && before.0 == before.1, "T3-M4's vitality as the player plays him: {before:?}");
    let droid = (name(player(&r.server)), player(&r.server).stats.appearance_type, player(&r.server).stats.portrait, player(&r.server).object.portrait_id);
    let (second, _) = save_and_load(&game, &r.server, "t3m4-hp");
    assert_eq!(second.party.table.as_ref().map(|t| t.controlled_npc), Some(8), "PT_CONTROLLED_NP");
    let p = player(&second);
    assert_eq!(max_hp(&second, p), before, "T3-M4's current and maximum hit points across a save and a load");
    assert_eq!((name(p), p.stats.appearance_type, p.stats.portrait, p.object.portrait_id), droid, "the player is T3-M4 still: his name, body and portrait");
    assert_eq!(second.party.creature_of_npc(8), Some(second.party.controlled_creature()), "CreateParty's is the player's creature");
}

/// FAULT 1. SwitchPlayerCharacter writes the player's own character into GAMEINPROGRESS:PC when the player begins to play an
/// NPC; nothing clears it, and every save imports it with the rest of GAMEINPROGRESS
/// (pc.utc in SAVEGAME.sav, as the library's 001EBO, 101PER and 201TEL hold). A save made while T3-M4 is played and loaded in
/// a second server must hold the Exile for a_end_001's SwitchPlayerCharacter(-1).
#[test]
fn a_save_made_while_t3m4_is_played_holds_the_exile_for_the_switch_back() {
    let Some(game) = game() else { return };
    let (mut r, _) = new_game(&game, "201TEL");
    let exile = (name(player(&r.server)), player(&r.server).stats.appearance_type);
    let pc = r.server.party.controlled_creature();
    // An item in the Exile's pack, which pc.utc keeps (a copy of one a creature of the area wears).
    let item = r.server.area.as_ref().unwrap().things().find_map(|t| match t {
        tsl_sim::Thing::Creature(c) if c.data.object.id.0 != pc => c.data.equipment.first().map(|e| e.1.clone()),
        _ => None,
    });
    let mut item = item.expect("a creature of 201TEL wears an item");
    item.object.id = r.server.ids.allocate(false);
    if let Some(tsl_sim::Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)) {
        c.data.inventory.push(item);
    }
    let exile_items = item_tags(player(&r.server));
    assert_eq!(int(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(8), Value::String("p_t3m4".into())]), 1);
    assert_eq!(int(&mut r, "SwitchPlayerCharacter", &[Value::Int(8)]), 1);
    assert!(r.server.party.pc_saved.is_some(), "the switch wrote GAMEINPROGRESS:PC");

    let (second, out) = save_and_load(&game, &r.server, "pc-utc");
    // pc.utc is in the save, beside the availnpcN files.
    let s = tsl_formats::save::Save::open(&out).unwrap();
    let archive = &s.game.as_ref().unwrap().archive;
    assert!(archive.find("pc", ResType(2027)).is_some(), "SAVEGAME.sav holds pc.utc");
    assert!(archive.find("availnpc8", ResType(2027)).is_some(), "and availnpc8.utc, the controlled NPC's");
    assert!(second.party.pc_saved.is_none(), "the second server's game wrote none yet: the file is the save's");

    // a_end_001 in the second server.
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r2 = Runner::new(second, defs);
    assert_eq!(int(&mut r2, "SwitchPlayerCharacter", &[Value::Int(-1)]), 1, "the switch back finds the Exile's file in the save");
    assert_eq!(r2.server.party.table.as_ref().unwrap().controlled_npc, -1);
    let p = player(&r2.server);
    assert_eq!((name(p), p.stats.appearance_type), exile, "the player is the Exile again");
    assert_eq!(p.stats.is_pc, 1);
    assert_eq!(item_tags(p), exile_items, "the Exile's worn items and pack, as pc.utc kept them");
    assert_eq!(r2.server.party.npcs, [-1]);
}

/// The move after the switch back in a loaded game. StartNewModule calls whatever the game
/// was started from: the player as it is now goes into TEMP:pifo and LoadCharacterStart makes the next module's player from it.
/// The simulation made a loaded game's next player from the save's Mod_PlayerList instead: a save made while T3-M4 was played
/// loaded, a_end_001's SwitchPlayerCharacter(-1), then the move to 101PER, and T3-M4 was the player of 101PER (a headless run of
/// the prologue saved at the hyperdrive and loaded: `ui: party slot 0: T3-M4, portrait "po_pt3m4", vitality 1/6` in 101PER).
#[test]
fn a_loaded_game_carries_the_player_it_has_now_into_the_next_module() {
    let Some(game) = game() else { return };
    let (mut r, _) = new_game(&game, "201TEL");
    let exile = (name(player(&r.server)), player(&r.server).stats.appearance_type);
    assert_eq!(int(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(8), Value::String("p_t3m4".into())]), 1);
    assert_eq!(int(&mut r, "SwitchPlayerCharacter", &[Value::Int(8)]), 1);
    let droid = name(player(&r.server));
    assert_ne!(droid, exile.0);
    let (second, out) = save_and_load(&game, &r.server, "pifo");
    assert_eq!(name(player(&second)), droid, "the save loads with T3-M4 played");
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r2 = Runner::new(second, defs);
    assert_eq!(int(&mut r2, "SwitchPlayerCharacter", &[Value::Int(-1)]), 1, "the switch back finds the Exile's file in the save");
    let log = r2.server.enter_module_at_logged(&out, "202TEL", Some(b"from_201tel")).expect("the party moves");
    assert!(log.iter().any(|l| l.contains("TEMP:pifo holds the player")), "{log:#?}");
    let p = player(&r2.server);
    assert_eq!((name(p), p.stats.appearance_type), exile, "the next module's player is the Exile the switch back made");
    assert_eq!(p.stats.is_pc, 1);
    assert_eq!(r2.server.party.table.as_ref().unwrap().controlled_npc, -1);
    assert_eq!(r2.server.party.npcs, [-1]);
}

#[test]
fn a_spawned_npc_who_is_no_member_is_in_the_save() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = new_game(&game, "201TEL");
    let at = r.server.area.as_ref().unwrap().creature(ObjectId(r.server.party.controlled_creature())).unwrap().data.object.position();
    assert_eq!(int(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(0), Value::String("p_atton".into())]), 1);
    let spot = location(&mut r, at);
    let atton = object(&mut r, "SpawnAvailableNPC", &[Value::Int(0), spot]);
    assert_eq!(int(&mut r, "AddPartyMember", &[Value::Int(0), Value::Object(atton)]), 1, "Atton is a member");
    // 107PER to 003EBO (the module's own load scripts are not run: 202TEL's arrest takes the party apart).
    r.server.enter_module_without_save("202TEL", Some(b"from_201tel")).expect("the party moves");
    let _ = &mut lenient;
    let member = r.server.party.creature_of_npc(0).expect("Atton is made in the next module as a member");
    assert_eq!(r.server.area.as_ref().unwrap().creature(ObjectId(member)).unwrap().data.party_member, 1);
    // ClearPlayerParty and SpawnAllAvailablePartyMembers.
    assert_eq!(int(&mut r, "RemoveNPCFromPartyToBase", &[Value::Int(0)]), 1);
    let at = r.server.area.as_ref().unwrap().creature(ObjectId(r.server.party.controlled_creature())).unwrap().data.object.position();
    let spot = location(&mut r, at);
    let hawk = object(&mut r, "SpawnAvailableNPC", &[Value::Int(0), spot]);
    assert_ne!(hawk, INVALID);
    {
        let c = &r.server.area.as_ref().unwrap().creature(ObjectId(hawk)).unwrap().data;
        assert_eq!(c.party_member, 0, "a creature made from a file is no party member until SetInParty");
        assert!(r.server.party.table.as_ref().unwrap().members.is_empty(), "the table lists no member");
    }
    let tag = r.server.area.as_ref().unwrap().creature(ObjectId(hawk)).unwrap().data.object.tag.clone();

    let (second, out) = save_and_load(&game, &r.server, "atton");
    let s = tsl_formats::save::Save::open(&out).unwrap();
    let archive = &s.game.as_ref().unwrap().archive;
    assert!(archive.find("availnpc0", ResType(2027)).is_some(), "UpdateMembers wrote availnpc0 from his creature");
    let in_module = second.area.as_ref().unwrap().things().any(|t| matches!(t, Thing::Creature(c) if c.data.object.tag == tag && c.data.party_member == 0));
    assert!(in_module, "Atton is in the module the save was made in, as the GIT holds him");
    assert_eq!(second.party.table.as_ref().unwrap().members.len(), 0);
}

#[test]
fn the_switch_back_reads_the_exiles_file_as_expected() {
    let Some(game) = game() else { return };
    let (mut r, _) = new_game(&game, "201TEL");
    let before = max_hp(&r.server, player(&r.server));
    let force = player(&r.server).stats.rules.current_force_points;
    // What the rules answer for her while an NPC is played in her place.
    let while_played = player(&r.server).rules_values(&tsl_world::rules::WithPlayedNpc { inner: &r.server.rules, played_npc: 8 });
    let own = player(&r.server).rules_values(&r.server.rules);
    let value = |o: &tsl_world::save::gff::Out, label: &str| o.value(label).map(|v| v as u16 as i16).expect(label);
    let current = before.0 - (before.1 - value(&while_played, "MaxHitPoints"));
    let current_force = force - (value(&own, "MaxForcePoints") - value(&while_played, "MaxForcePoints"));
    assert_ne!(value(&while_played, "MaxHitPoints"), before.1, "the two maximums differ for this character (the test means something)");

    assert_eq!(int(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(8), Value::String("p_t3m4".into())]), 1);
    assert_eq!(int(&mut r, "SwitchPlayerCharacter", &[Value::Int(8)]), 1);
    let (second, _) = save_and_load(&game, &r.server, "switch-back-points");
    assert_eq!(int(&mut r, "SwitchPlayerCharacter", &[Value::Int(-1)]), 1);
    let p = player(&r.server);
    assert_eq!((max_hp(&r.server, p), p.stats.rules.current_force_points), ((current, before.1), current_force), "in the same game");
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r2 = Runner::new(second, defs);
    assert_eq!(int(&mut r2, "SwitchPlayerCharacter", &[Value::Int(-1)]), 1);
    let p = player(&r2.server);
    assert_eq!((max_hp(&r2.server, p), p.stats.rules.current_force_points), ((current, before.1), current_force), "after a save and a load");
}
