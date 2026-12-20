//! The simulation written as a saved game (tsl-sim `save.rs`, "The standalone
//! writer"), round trip: the 201TEL test save loaded into a server, things changed in it (a door
//! opened, a creature killed, an item added to the party's, a global set), the party taken through
//! the transition into 202TEL where more is changed, the game saved, and the written save loaded
//! into a second server and compared with the first field by field. Needs the install and the
//! test saves (skipped without them). The written files go to a scratch folder, never into the
//! test save or the install.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use tsl_nwscript::commands::globals::{self as gl, Kind};
use tsl_sim::Thing;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;
use tsl_world::save::env::{GameEnv, WriteOptions};

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn places() -> Option<(PathBuf, PathBuf)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("201TEL");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 201TEL test save; skipped");
        return None;
    }
    Some((game, save))
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target").join("save-game-tests").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// What a module's objects hold that the save carries: by id, a line per object.
fn digest(server: &Server) -> BTreeMap<u32, String> {
    let area = server.area.as_ref().unwrap();
    let mut out = BTreeMap::new();
    for t in area.things() {
        let o = t.object();
        let party = server.party.creatures.contains(&o.id.0);
        let line = match t {
            Thing::Creature(c) if !party => format!("creature {} at {:?} hp {} items {}", String::from_utf8_lossy(&o.tag), o.position.map(f32::from_bits), c.data.object.current_hp as i32, c.data.inventory.len()),
            Thing::Door(d) => format!("door {} open {} {}", String::from_utf8_lossy(&o.tag), d.open_state, d.current_open_state),
            Thing::Placeable(p) => format!("placeable {} items {}", String::from_utf8_lossy(&o.tag), p.inventory.len()),
            Thing::Item(i) => format!("item {}", String::from_utf8_lossy(&i.object.tag)),
            _ => continue,
        };
        out.insert(o.id.0, line);
    }
    out
}

/// A creature that isn't the party's, with hit points, to kill.
fn victim(server: &Server) -> u32 {
    let area = server.area.as_ref().unwrap();
    area.things()
        .find_map(|t| match t {
            Thing::Creature(c) if !server.party.creatures.contains(&c.data.object.id.0) && c.data.stats.is_pc == 0 && c.data.object.current_hp > 1 && c.data.object.plot == 0 && c.data.object.min_one_hp == 0 => Some(c.data.object.id.0),
            _ => None,
        })
        .expect("a creature to kill")
}

fn kill(server: &mut Server, id: u32) {
    if let Some(Thing::Creature(c)) = server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
        c.data.object.current_hp = 0;
    }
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

/// A number global the table has, and its name.
fn a_number_global(server: &Server) -> Vec<u8> {
    let image = &server.globals;
    (0..gl::ENTRIES)
        .find_map(|i| {
            let at = i * gl::ENTRY_SIZE;
            let word = u16::from_le_bytes([image.bytes[at + gl::ENTRY_WORD], image.bytes[at + gl::ENTRY_WORD + 1]]);
            (image.bytes[at] != 0 && word >> 14 == gl::KIND_NUMBER).then(|| image.bytes[at..at + gl::ENTRY_WORD].iter().copied().take_while(|&b| b != 0).collect())
        })
        .expect("a number global")
}

#[test]
fn a_game_saved_after_a_transition_loads_as_it_was() {
    let Some((game, save)) = places() else { return };
    let env = GameEnv::open(&game).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);

    // In 201TEL: a door opened, a creature killed, an item added to the party's, a global set.
    let door_201 = open_a_door(&mut r.server);
    let dead_201 = victim(&r.server);
    kill(&mut r.server, dead_201);
    let global = a_number_global(&r.server);
    r.server.globals.set(&global, Kind::Number, 5);
    let held = r.server.party.items.len();
    if let Some(item) = r.server.party.items.first().cloned() {
        let mut copy = item;
        copy.object.id = r.server.ids.allocate(false);
        r.server.party.items.push(copy);
    }
    let in_201 = digest(&r.server);
    // Some game time passes (the clock moves).
    r.server.clock.advance(7_000_000);

    // The transition, and changes in 202TEL.
    r.server.enter_module_at(&save, "202TEL", Some(b"from_201tel")).unwrap();
    r.scripts.clear();
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    let door_202 = open_a_door(&mut r.server);
    let dead_202 = victim(&r.server);
    kill(&mut r.server, dead_202);
    let in_202 = digest(&r.server);
    assert!(r.server.visited.contains_key("201tel"), "201tel was kept as left");

    // Saved, into a scratch folder.
    let mut saved = env.load(&save).unwrap();
    let report = r.server.save_game(&mut saved, &env.res, &env.talk, Some(1234)).expect("saves");
    assert_eq!((report.module.as_str(), report.left.as_slice()), ("202tel", &["201tel".to_string()][..]), "{report:?}");
    let out = scratch("transition").join("000004 - Game3");
    let options = WriteOptions { name: Some(b"round trip".to_vec()), overwrite: true, ..WriteOptions::default() };
    env.write(&mut saved, &out, &options).expect("written");

    // A second server on the written save: 202TEL as it stood.
    let mut second = Server::load_save(&game, &out).expect("the written save loads");
    assert_eq!(second.module.name.to_ascii_lowercase(), "202tel");
    assert_eq!(digest(&second), in_202, "202TEL's objects");
    assert_eq!(second.globals.get(&global, Kind::Number), 5, "the global");
    assert_eq!(second.party.items.len(), held + usize::from(held > 0), "the party's items");
    assert_eq!(second.party.creatures.len(), r.server.party.creatures.len(), "the party");
    // The clock: Mod_PauseDay and Mod_PauseTime hold the world time the save stopped it at (the
    // load unpauses from them), the start fields the minute, second and millisecond.
    let now = r.server.clock.world_time().unwrap();
    assert_eq!((second.clock.paused_day, second.clock.paused_time), now, "the world time");
    let (a, b) = (second.clock.now().unwrap(), r.server.clock.now().unwrap());
    assert_eq!((a.minute, a.second, a.millisecond), (b.minute, b.second, b.millisecond), "the clock");
    assert!(matches!(second.area.as_ref().unwrap().get(ObjectId(door_202)), Some(Thing::Door(d)) if d.current_open_state == tsl_sim::door::OPEN_FRONT));
    assert!(second.area.as_ref().unwrap().creature(ObjectId(dead_202)).is_none_or(|c| c.data.object.current_hp as i32 <= 0), "the creature killed in 202TEL");

    // Back in 201TEL from the saved state of the module the party left.
    second.enter_module_at(&out, "201TEL", None).unwrap();
    assert_eq!(digest(&second), in_201, "201TEL's objects as the party left them");
    assert!(matches!(second.area.as_ref().unwrap().get(ObjectId(door_201)), Some(Thing::Door(d)) if d.current_open_state == tsl_sim::door::OPEN_FRONT));
    assert!(second.area.as_ref().unwrap().creature(ObjectId(dead_201)).is_none_or(|c| c.data.object.current_hp as i32 <= 0), "the creature killed in 201TEL");
}

/// PT_TUT_WND_SHOWN: CSWPartyTable::SaveTableInfo writes the in-game GUI's (0x21 bytes), the rows a
/// tutorial window was shown for.
/// A row marked after the load is in the written save, and the rows the save had stay.
#[test]
fn the_tutorial_windows_shown_are_saved() {
    let Some((game, save)) = places() else { return };
    let env = GameEnv::open(&game).unwrap();
    let mut server = Server::load_save(&game, &save).unwrap();
    let before = server.party.table.as_ref().map(|t| t.tutorials_shown.clone()).unwrap_or_default();
    let table = server.party.table.as_mut().expect("the save's party table");
    table.tutorials_shown.resize(0x21, 0);
    // Row 59 (E3_Demo_Kill, which no script of the game shows): byte 7, bit 3.
    assert_eq!(table.tutorials_shown[7] & (1 << 3), 0, "the save has row 59 clear");
    table.tutorials_shown[7] |= 1 << 3;
    let mut saved = env.load(&save).unwrap();
    server.save_game(&mut saved, &env.res, &env.talk, Some(10)).expect("saves");
    let out = scratch("tutorials").join("000004 - Game3");
    let options = WriteOptions { name: Some(b"tutorials".to_vec()), overwrite: true, ..WriteOptions::default() };
    env.write(&mut saved, &out, &options).expect("written");
    let second = Server::load_save(&game, &out).expect("loads");
    let bits = second.party.table.as_ref().map(|t| t.tutorials_shown.clone()).unwrap_or_default();
    assert_eq!(bits.len(), 0x21);
    assert_ne!(bits[7] & (1 << 3), 0, "row 59 saved");
    for (i, b) in before.iter().enumerate() {
        assert_eq!(bits[i] & b, *b, "byte {i}: the save's own rows kept");
    }
}

/// Every struct's labels in write order, by path with the list indices dropped: the first
/// element of each list stands for it (an element that lacks a field the first has is read in the
/// other files').
fn shape(out: &tsl_world::save::Out, path: &str, into: &mut BTreeMap<String, Vec<Vec<String>>>) {
    use tsl_world::save::F;
    let labels: Vec<String> = out.fields.iter().map(|(l, _)| l.clone()).collect();
    into.entry(path.to_string()).or_default().push(labels);
    for (l, f) in &out.fields {
        match f {
            F::Struct(s) => shape(s, &format!("{path}/{l}"), into),
            F::List(items) => {
                for e in items {
                    shape(e, &format!("{path}/{l}[]"), into);
                }
            }
            _ => {}
        }
    }
}

fn archive_shapes(bytes: &[u8], module: &str) -> BTreeMap<String, Vec<Vec<String>>> {
    let mut into = BTreeMap::new();
    let entries = tsl_world::save::game::erf_entries(bytes).expect("an archive");
    let (_, _, state) = entries.iter().find(|e| e.1 == tsl_world::save::game::restype::SAV && e.0.eq_ignore_ascii_case(module)).expect("the module's state");
    for (name, t, b) in tsl_world::save::game::erf_entries(state).unwrap() {
        if let Some(top) = tsl_world::save::game::raw(&b) {
            shape(&top, &format!("{name}.{t}"), &mut into);
        }
    }
    into
}

/// The labels of a struct in the order they came, against the game's files of the same module:
/// every struct path the game's file has is there, each struct's labels are in the game's order (a
/// label the game's elements have and ours lack, or the reverse, is listed; the ones that vary by
/// object are allowed), and what differs is returned.
fn compare_shapes(ours: &BTreeMap<String, Vec<Vec<String>>>, theirs: &BTreeMap<String, Vec<Vec<String>>>) -> Vec<String> {
    let mut problems = Vec::new();
    for (path, exe) in theirs {
        // (A list of structs ours leaves empty is content, not shape; a label ours lacks is
        // reported where the struct holding it is.)
        let Some(mine) = ours.get(path) else { continue };
        // The union of the labels in each side, in order of first appearance.
        let union = |sets: &Vec<Vec<String>>| {
            let mut all: Vec<String> = Vec::new();
            for set in sets {
                for l in set {
                    if !all.contains(l) {
                        all.push(l.clone());
                    }
                }
            }
            all
        };
        let (a, b) = (union(mine), union(exe));
        let common: Vec<&String> = a.iter().filter(|l| b.contains(l)).collect();
        let theirs_common: Vec<&String> = b.iter().filter(|l| a.contains(l)).collect();
        if common != theirs_common {
            problems.push(format!("{path}: order differs: ours {common:?} exe {theirs_common:?}"));
        }
        // What the simulation has no writer for and a module made from its templates has none to
        // carry: the explored map, the combat round, the
        // follow info, a player's level-up records, the listen patterns.
        const GAPS: [&str; 5] = ["AreaMap", "CombatRoundData", "FollowInfo", "LvlStatList", "ExpressionList"];
        let missing: Vec<&String> = b.iter().filter(|l| !a.contains(l) && !GAPS.contains(&l.as_str())).collect();
        let extra: Vec<&String> = a.iter().filter(|l| !b.contains(l)).collect();
        if !missing.is_empty() || !extra.is_empty() {
            problems.push(format!("{path}: ours lacks {missing:?}, ours adds {extra:?}"));
        }
    }
    problems
}

/// The files the simulation writes for a module have the field sets and the order the game's
/// files of the same module have: 202tel, written from the simulation after a transition into it
/// against the 231TEL test save's 202tel state; and
/// 201tel, written from the simulation as the current module, against the 201TEL save's own.
#[test]
fn the_written_files_have_expected_field_sets_and_order() {
    let Some((game, save)) = places() else { return };
    let library = save.parent().unwrap().to_path_buf();
    let exe_231 = library.join("231TEL").join("SAVEGAME.sav");
    if !exe_231.is_file() {
        return;
    }
    let env = GameEnv::open(&game).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    r.server.enter_module_at(&save, "202TEL", Some(b"from_201tel")).unwrap();
    r.scripts.clear();
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    let mut saved = env.load(&save).unwrap();
    r.server.save_game(&mut saved, &env.res, &env.talk, None).expect("saves");
    let out = scratch("shapes").join("000004 - Game3");
    env.write(&mut saved, &out, &WriteOptions { overwrite: true, ..WriteOptions::default() }).unwrap();
    let ours = std::fs::read(out.join("SAVEGAME.sav")).unwrap();
    let mut report = Vec::new();
    for (module, exe_file) in [("202tel", exe_231.clone()), ("201tel", save.join("SAVEGAME.sav"))] {
        let exe = std::fs::read(exe_file).unwrap();
        let problems = compare_shapes(&archive_shapes(&ours, module), &archive_shapes(&exe, module));
        report.push((module, problems));
    }
    for (module, problems) in &report {
        eprintln!("{module}: {} structs differ", problems.len());
        for p in problems.iter().take(40) {
            eprintln!("  {p}");
        }
    }
    let total: usize = report.iter().map(|r| r.1.len()).sum();
    assert_eq!(total, 0, "field sets or order differ from the game's files");
}

/// A module the save holds no state for (101PER, from the 001EBO save), entered and saved: its
/// state is made from the module's own files, and has the field sets and order of the game's
/// 101per state in the 101PER test save; the written save loads in a second server.
#[test]
fn a_module_first_entered_is_written_from_its_templates() {
    let Some((game, _)) = places() else { return };
    let library = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" });
    let (start, exe) = (library.join("001EBO"), library.join("101PER").join("SAVEGAME.sav"));
    if !start.is_dir() || !exe.is_file() {
        return;
    }
    let env = GameEnv::open(&game).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &start).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    r.server.enter_module(&start, "101PER").unwrap();
    r.scripts.clear();
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    let dead = victim(&r.server);
    kill(&mut r.server, dead);
    let door = open_a_door(&mut r.server);
    let here = digest(&r.server);
    let mut saved = env.load(&start).unwrap();
    let report = r.server.save_game(&mut saved, &env.res, &env.talk, None).expect("saves");
    assert_eq!(report.module, "101per", "{report:?}");
    let out = scratch("first").join("000004 - Game3");
    env.write(&mut saved, &out, &WriteOptions { overwrite: true, ..WriteOptions::default() }).unwrap();
    let ours = std::fs::read(out.join("SAVEGAME.sav")).unwrap();
    let problems = compare_shapes(&archive_shapes(&ours, "101per"), &archive_shapes(&std::fs::read(exe).unwrap(), "101per"));
    for p in &problems {
        eprintln!("  {p}");
    }
    assert!(problems.is_empty(), "{} structs differ", problems.len());
    let second = Server::load_save(&game, &out).expect("loads");
    assert_eq!(second.module.name.to_ascii_lowercase(), "101per");
    assert_eq!(digest(&second), here);
    assert!(matches!(second.area.as_ref().unwrap().get(ObjectId(door)), Some(Thing::Door(d)) if d.current_open_state == tsl_sim::door::OPEN_FRONT));
}
