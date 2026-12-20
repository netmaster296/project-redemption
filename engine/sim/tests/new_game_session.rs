//! A new game's session: a game
//! started from a character file with no save behind it crosses a module boundary as the game's
//! module change carries it ( TEMP:pifo and GAMEINPROGRESS, kept in memory:
//! `Server::enter_module_without_save`), and its first save is written from the simulation alone
//! over `GameEnv::new_game`'s base, then loads in a second server where the first stood. The
//! character file is the character generation's quick character (tsl-world's chargen, the BIC
//! writes). Needs the install (skipped without it); writes only into a scratch folder.

use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_nwscript::commands::globals::Kind;
use tsl_sim::Thing;
use tsl_sim::script::{Lenient, Runner};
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
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target").join("new-game-session-tests").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The character generation's quick character (the class selection's fifth, rand seed 11) named
/// "Meetra Surik", as Play writes it.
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

fn player(server: &Server) -> &tsl_world::Creature {
    let pc = *server.party.creatures.first().expect("a player");
    &server.area.as_ref().unwrap().creature(ObjectId(pc)).expect("the player is in the area").data
}

fn name(c: &tsl_world::Creature) -> Vec<u8> {
    c.stats.first_name.strings.first().map(|s| s.1.clone()).unwrap_or_default()
}

fn open_a_door(server: &mut Server) -> u32 {
    let area = server.area.as_mut().unwrap();
    let id = area
        .things()
        .find_map(|t| match t {
            Thing::Door(d) if d.current_open_state == tsl_sim::door::CLOSED => Some(d.object.id),
            _ => None,
        })
        .expect("a closed door");
    if let Some(Thing::Door(d)) = area.objects.get_mut(&id) {
        d.open_state = tsl_sim::door::OPEN_FRONT;
        d.current_open_state = tsl_sim::door::OPEN_FRONT;
    }
    id.0
}

/// The party table a new game holds from its start: cleared table with
/// CreateParty's name; SetReturnStrref's values as the clear sets them.
#[test]
fn a_new_game_has_the_cleared_party_table_with_the_players_name() {
    let Some(game) = game() else { return };
    let (r, _) = new_game(&game, "201TEL");
    let t = r.server.party.table.as_ref().expect("a party table");
    assert_eq!(t.pc_name, "Meetra Surik");
    assert_eq!((t.controlled_npc, t.credits, t.xp_pool, t.members.len(), t.puppets.len()), (-1, 0, 0, 0, 0));
    assert_eq!(t.influence, vec![-1; 12]);
    assert!(t.npcs.iter().all(|a| !a.available && a.selectable), "{:?}", t.npcs);
    assert_eq!(t.pazaak_cards.iter().take(23).copied().collect::<Vec<_>>(), [vec![1; 10], vec![0; 13]].concat());
    assert_eq!(t.pazaak_side_deck, vec![-1; 10]);
    assert_eq!(t.galaxy_map.map(|m| (m.planets, m.selected)), Some((0, -1)));
    assert!(!t.cost_multipliers.is_empty() && t.cost_multipliers.iter().all(|&m| m == 1.0));
    assert_eq!(r.server.return_strref, [1, 0x7db3, 0xa488]);
}

/// Through 201TEL's door into 202TEL without a save: the player comes along (a new player id from
/// 202TEL's counter, its name, hit points, variables), the globals too, 201TEL is kept as left;
/// back in 201TEL the door opened there is open.
#[test]
fn a_new_game_crosses_a_module_boundary_without_a_save() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = new_game(&game, "201TEL");
    let door = open_a_door(&mut r.server);
    let pc = *r.server.party.creatures.first().unwrap();
    let (hp, appearance) = (player(&r.server).object.current_hp, player(&r.server).stats.appearance_type);
    r.server.state_mut(pc).locals[3] = 7;
    r.server.globals.set(b"G_PC_LEVEL", Kind::Number, 2);
    // An item in the player's pack (a copy of one a creature of 201TEL wears, made anew).
    let item = r.server.area.as_ref().unwrap().things().find_map(|t| match t {
        Thing::Creature(c) if c.data.object.id.0 != pc => c.data.equipment.first().map(|e| e.1.clone()),
        _ => None,
    });
    let mut item = item.expect("a creature of 201TEL wears an item");
    item.object.id = r.server.ids.allocate(false);
    let (item_id, item_tag) = (item.object.id.0, item.object.tag.clone());
    if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)) {
        c.data.inventory.push(item);
    }

    let log = r.server.enter_module_without_save("202TEL", Some(b"from_201tel")).expect("the party moves");
    r.scripts.clear();
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    for line in &log {
        eprintln!("{line}");
    }
    assert!(log.iter().any(|l| l.contains("TEMP:pifo holds the player")), "{log:?}");
    assert!(log.iter().any(|l| l.contains("202TEL loads from its templates")), "{log:?}");
    assert_eq!(r.server.module.name.to_ascii_lowercase(), "202tel");
    assert!(r.server.visited.contains_key("201tel"), "201TEL kept as left");
    assert_eq!(r.server.party.creatures.len(), 1);
    let p = player(&r.server);
    assert_eq!(name(p), b"Meetra Surik");
    assert_eq!((p.object.current_hp, p.stats.appearance_type), (hp, appearance));
    assert_eq!(p.party_member, 1);
    let pc2 = p.object.id.0;
    assert!(pc2 >= 0x7f00_0000, "a player id: {pc2:#x}");
    assert_eq!(r.server.states.get(&pc2).map(|s| s.locals[3]), Some(7), "the player's variables came along");
    // LoadCharacterFromIFO(-1)'s ReadItemsFromGff(0, ...): the item came along as a new object.
    assert_eq!(p.inventory.len(), 1);
    assert_eq!(p.inventory[0].object.tag, item_tag);
    assert_ne!(p.inventory[0].object.id.0, item_id, "a new object id");
    assert_eq!(r.server.globals.get(b"G_PC_LEVEL", Kind::Number), 2);
    // At the waypoint the transition names (MovePlayerToArea), within the safe location's reach.
    let wp = r.server.area.as_ref().unwrap().things().find_map(|t| match t {
        Thing::Waypoint(w) if w.object.tag.eq_ignore_ascii_case(b"from_201tel") => Some(w.object.position()),
        _ => None,
    });
    let at = p.object.position();
    let wp = wp.expect("202TEL has the waypoint from_201tel");
    let d = ((at[0] - wp[0]).powi(2) + (at[1] - wp[1]).powi(2)).sqrt();
    assert!(d < 3.0, "the player at {at:?}, the waypoint at {wp:?}");

    r.server.enter_module_without_save("201TEL", None).expect("back");
    assert!(matches!(r.server.area.as_ref().unwrap().get(ObjectId(door)), Some(Thing::Door(d)) if d.current_open_state == tsl_sim::door::OPEN_FRONT), "201TEL as the party left it");
    assert_eq!(name(player(&r.server)), b"Meetra Surik");
}

/// The client's conversation GUI outlives a module change: a
/// viewer recording the server's calls on it (`Dialogues::gui_feed`) still records them in the next module, emptied of
/// the old one's. A fresh server's feed is off, which left every conversation after the prologue without a window.
#[test]
fn the_conversation_guis_feed_outlives_a_module_change() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = new_game(&game, "201TEL");
    r.server.dialogue.gui_feed = Some(Default::default());
    r.server.enter_module_without_save("202TEL", None).expect("the party moves");
    r.scripts.clear();
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    assert!(r.server.dialogue.gui_feed.is_some(), "the feed is still on in 202TEL");
    // Off stays off: a server nobody records for does not start recording.
    let (mut r, _) = new_game(&game, "201TEL");
    r.server.enter_module_without_save("202TEL", None).expect("the party moves");
    assert!(r.server.dialogue.gui_feed.is_none());
}

/// A new game's save keeps the area's placed cameras: SavePlaceableCameras writes the CameraList into the GIT the engine
/// saves (its own 101PER save holds 43 entries), and a second server on the save has them (LoadPlaceableCameras). The
/// save's base was an empty GIT, so a game saved from a new game's session came back with no placed camera and every
/// conversation with one framed the origin (the cutscene audit's scene runs from the viewer's own saves).
#[test]
fn a_new_games_save_keeps_the_areas_placed_cameras() {
    let Some(game) = game() else { return };
    let env = GameEnv::open(&game).unwrap();
    let (r, _lenient) = new_game(&game, "101PER");
    let cameras = r.server.cutscene.cameras.len();
    assert!(cameras > 0, "101PER's module GIT has a CameraList");
    let mut saved = env.new_game();
    r.server.save_game(&mut saved, &env.res, &env.talk, Some(1)).expect("saves");
    let out = scratch("cameras").join("000004 - Game3");
    let nfo = tsl_world::save::game::Nfo { last_module: b"101per".to_vec(), pc_name: b"Meetra Surik".to_vec(), area_name: b"Peragus".to_vec(), played: 1, ..Default::default() };
    let options = WriteOptions { name: Some(b"cameras".to_vec()), number: Some(4), overwrite: true, nfo: Some(nfo), ..WriteOptions::default() };
    env.write(&mut saved, &out, &options).expect("written");
    let second = Server::load_save(&game, &out).expect("the written save loads");
    assert_eq!(second.cutscene.cameras.len(), cameras, "the saved area's placed cameras");
}

/// The first save of a game never saved: the new game's base (`GameEnv::new_game`), the
/// simulation's state over it, written as the game's save path writes a folder, then loaded by a
/// second server: the module, the player and its spot, the globals, the party table, the module
/// left and its door, savenfo.res's LASTMODULE and PCNAME, repute.fac.
#[test]
fn a_new_games_first_save_loads_where_it_stood() {
    let Some(game) = game() else { return };
    let env = GameEnv::open(&game).unwrap();
    let (mut r, mut lenient) = new_game(&game, "201TEL");
    let door = open_a_door(&mut r.server);
    r.server.globals.set(b"G_PC_LEVEL", Kind::Number, 3);
    r.server.enter_module_without_save("202TEL", Some(b"from_201tel")).unwrap();
    r.scripts.clear();
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    let at = player(&r.server).object.position();

    let mut saved = env.new_game();
    let report = r.server.save_game(&mut saved, &env.res, &env.talk, Some(61)).expect("saves");
    assert_eq!((report.module.as_str(), report.left.as_slice()), ("202tel", &["201tel".to_string()][..]), "{report:?}");
    assert!(report.repute, "repute.fac from the simulation: {report:?}");
    let out = scratch("first-save").join("000004 - Game3");
    let nfo = tsl_world::save::game::Nfo { last_module: b"202tel".to_vec(), pc_name: b"Meetra Surik".to_vec(), area_name: b"Citadel Station - Entertainment".to_vec(), played: 61, ..Default::default() };
    let options = WriteOptions { name: Some(b"first".to_vec()), number: Some(4), overwrite: true, nfo: Some(nfo), ..WriteOptions::default() };
    env.write(&mut saved, &out, &options).expect("written");
    for f in ["savenfo.res", "SAVEGAME.sav", "PARTYTABLE.res", "GLOBALVARS.res"] {
        assert!(out.join(f).is_file(), "{f}");
    }

    // What the readers make of it: tsl-formats' Save (the save screen's and `tsl save`'s) ...
    let s = tsl_formats::save::Save::open(&out).expect("tsl-formats reads it");
    let info = s.info.as_ref().expect("savenfo.res");
    assert_eq!(info.last_module.to_ascii_lowercase(), "202tel");
    assert_eq!(s.party.as_ref().map(|t| t.pc_name.as_str()), Some("Meetra Surik"));
    let archive = s.game.as_ref().expect("SAVEGAME.sav");
    for (name, t) in [("201tel", 2057u16), ("202tel", 2057), ("repute", 2038), ("inventory", 0)] {
        assert!(archive.archive.find(name, ResType(t)).is_some(), "{name} in GAMEINPROGRESS");
    }
    // ... and a second server on it.
    let mut second = Server::load_save(&game, &out).expect("the written save loads");
    assert_eq!(second.module.name.to_ascii_lowercase(), "202tel");
    let p = player(&second);
    assert_eq!(name(p), b"Meetra Surik");
    let b = p.object.position();
    assert!((0..3).all(|i| (at[i] - b[i]).abs() < 1e-3), "the player at {at:?}, then {b:?}");
    assert_eq!(second.globals.get(b"G_PC_LEVEL", Kind::Number), 3);
    assert_eq!(second.party.table.as_ref().map(|t| t.pc_name.as_str()), Some("Meetra Surik"));
    second.enter_module_at(&out, "201TEL", None).unwrap();
    assert!(matches!(second.area.as_ref().unwrap().get(ObjectId(door)), Some(Thing::Door(d)) if d.current_open_state == tsl_sim::door::OPEN_FRONT), "201TEL's door as the party left it");
}
