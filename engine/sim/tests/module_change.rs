use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_nwscript::commands::globals::Kind;
use tsl_nwscript::vm::Value;
use tsl_sim::movies::Source;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_sim::transition::Destination;
use tsl_world::ObjectId;
use tsl_world::chargen::{Character, Rand, Tables};

fn game() -> Option<PathBuf> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    if !game.join("chitin.key").exists() {
        eprintln!("no install; skipped");
        return None;
    }
    Some(game)
}

/// The character generation's quick character (the class selection's fifth, rand seed 11), as
/// Play writes it (new_game_session.rs's).
fn bic(game: &Path) -> Vec<u8> {
    let res = tsl_sim::lifecycle::base_resources(game).unwrap();
    let t = Tables::load(|name| res.read(name, ResType(2017)).ok().flatten()).expect("the tables");
    let mut c = Character::class_selection(&t, &mut Rand(11)).remove(4);
    c.quick(&t);
    c.set_name(b"Meetra Surik").unwrap();
    c.bic(&t)
}

fn s(t: &str) -> Value {
    Value::String(t.into())
}

/// The player's position in the simulation.
fn player_at(r: &Runner) -> [f32; 3] {
    let pc = *r.server.party.creatures.first().expect("a player");
    r.server.area.as_ref().unwrap().creature(ObjectId(pc)).expect("the player in the area").data.object.position()
}

/// The index of the first log line containing `text`.
fn line(log: &[String], text: &str) -> usize {
    log.iter().position(|l| l.contains(text)).unwrap_or_else(|| panic!("no line with {text:?} in:\n{}", log.join("\n")))
}

/// A new game in 001EBO asks StartNewModule("101per", "", movies): one frame later the move is
/// handed over in the game's order, and the viewer's move puts the party at 101PER's entry point
/// with the clock as the engine leaves it.
#[test]
fn start_new_module_moves_a_new_game_from_001ebo_to_101per() {
    let Some(game) = game() else { return };
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::new_game(&game, "001ebo", &bic(&game), 0).expect("the new game starts"), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    for _ in 0..3 {
        r.frame(33_333, &mut lenient);
    }
    let pc = *r.server.party.creatures.first().unwrap();
    // The three conversion numbers, set so their clearing shows.
    for name in tsl_sim::transition::MODULE_CHANGE_NUMBERS {
        assert!(r.server.globals.set(name, Kind::Number, 1), "{} in the catalogue", String::from_utf8_lossy(name));
    }
    tsl_sim::module_change::take_log(&mut r);
    // The opening's own movie (a_bet3m4's PlayMovie), shown by the viewer before this.
    while let Some(q) = r.server.movies.take() {
        let Server { movies, clock, .. } = &mut r.server;
        movies.finish(q.source, 0, clock);
    }

    // The routine:, the module and waypoint, the movies listed; nothing moves or plays yet.
    let mut args = vec![s("101per"), s("")];
    args.extend(["permov01", "permov01", "nosuchmovie", "", "", ""].map(s));
    assert!(matches!(r.engine_call("StartNewModule", &args, pc), Answer::Push(v) if v.is_empty()));
    let p = &r.server.presentation;
    assert_eq!((p.move_to_module, p.module.as_str(), p.waypoint.as_str(), p.module_change), (1, "101per", "", 0));
    // AddMovieToExoArrayList: the missing file and the empty names refused, the second permov01 not added again.
    assert_eq!(r.server.movies.load, ["permov01"]);
    assert!(r.server.movies.requests.is_empty() && !r.server.movies.load_playing);
    assert!(r.transitions.is_empty());
    let paused_before = r.server.clock.paused;

    // The frame: MainLoop's module change.
    r.frame(33_333, &mut lenient);
    let log = tsl_sim::module_change::take_log(&mut r);
    eprintln!("{}", log.join("\n"));
    for name in tsl_sim::transition::MODULE_CHANGE_NUMBERS {
        assert_eq!(r.server.globals.get(name, Kind::Number), 0, "{}", String::from_utf8_lossy(name));
    }
    assert_eq!(r.transitions, [Destination { module: "101per".into(), tag: Vec::new() }]);
    let p = &r.server.presentation;
    assert_eq!((p.move_to_module, p.module_change), (0, 1), "cleared, set");
    // The load movies were requested before the move, and they paused the world timer.
    let m = &r.server.movies;
    assert_eq!(m.requests.len(), 1);
    assert_eq!((m.requests[0].source, m.requests[0].movies.as_slice()), (Source::ModuleLoad, &["permov01".to_string()][..]));
    assert!(m.load_playing);
    assert_ne!(r.server.clock.paused, paused_before);
    // The world time as MainLoop kept it (its snapshot came before the module change).
    let world_kept = r.server.clock.world_time().unwrap();
    // The order of MainLoop's and StartNewModule's steps.
    let order = [
        "000_Human_Conf_Active set to 0 (was 1)",
        "000_Beast_Conf_Active set to 0 (was 1)",
        "000_Droid_Conf_Active set to 0 (was 1)",
        "the world time kept for the next module",
        "UpdateMembers(0)",
        "StartNewModule(\"101per\")",
        "SetGlobalDialogState(0)",
        "PlayLoadModuleMovies: permov01 requested before the move",
        "MODULES:101per.mod found",
        "= 1",
        &format!(": the player {pc:#x} leaves the area"),
        "(TEMP:pifo): 1",
        "(the module's state kept): 1",
        "modulesave.2da loaded",
        "DoModuleEnterSaveCleanup(101per): the save group's modules [\"001ebo\", \"002ebo\"]",
        "GAMEINPROGRESS:001ebo.sav the module being left: its state is kept by first and dropped at the move",
        "AutoSaveOnEnteringModule(101per): AutoSaveOnEnter Some(\"force\"), 0: 1",
        "DoPCAutosave(101per): no autosave pending",
        "LoadModule(101per): the move handed over (to \"101per\" at \"\")",
        "StartNewModule answered 0",
    ];
    let at: Vec<usize> = order.iter().map(|t| line(&log, t)).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "out of the game's order: {at:?}");

    // While is 1 another StartNewModule is refused by StartNewModule itself (0): no second move.
    let mut again = vec![s("002ebo"), s("")];
    again.extend(["", "", "", "", "", ""].map(s));
    r.engine_call("StartNewModule", &again, pc);
    r.frame(33_333, &mut lenient);
    let log = tsl_sim::module_change::take_log(&mut r);
    line(&log, "is 1: a module change is in progress");
    assert_eq!(r.transitions.len(), 1);
    assert_eq!(r.server.presentation.move_to_module, 0);
    // The paused world timer stood still over that frame.
    assert_eq!(r.server.clock.world_time().unwrap(), world_kept);

    // The viewer's move (playsim.rs enter_at for a game never saved), then the load's events.
    let destination = r.transitions.drain(..).next_back().unwrap();
    let start = (!destination.tag.is_empty()).then_some(destination.tag.as_slice());
    let lines = r.server.enter_module_without_save(&destination.module, start).expect("the move");
    eprintln!("{}", lines.join("\n"));
    // kept 001EBO's state before DoModuleEnterSaveCleanup(101PER) removed the save group's
    // (001EBO's and 002EBO's) GAMEINPROGRESS files: none is kept after the move.
    assert!(r.server.visited.is_empty(), "kept after the move: {:?}", r.server.visited.keys().collect::<Vec<_>>());
    assert!(r.server.presentation.dropped_on_enter.is_empty(), "the move takes the list");
    r.scripts.clear();
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    assert!(r.server.module.name.eq_ignore_ascii_case("101per"), "{}", r.server.module.name);
    assert!(r.server.module.entry_area.eq_ignore_ascii_case("101per"));
    // The party (the player alone) at module.ifo's entry point (MovePlayerToArea's start with no
    // waypoint, ComputeSafeLocation round it).
    let at = player_at(&r);
    let entry = r.server.module.entry_position;
    let d = ((at[0] - entry[0]).powi(2) + (at[1] - entry[1]).powi(2)).sqrt();
    assert!(d < 0.5 && (at[2] - entry[2]).abs() < 1.0, "the player at {at:?}, the entry point {entry:?}");
    assert_eq!(r.server.party.creatures.len(), 1);
    // LoadModuleFinish's 0 in the new module; the world time is the one kept, still
    // paused by the load movies, which the viewer's WaitForMovie(1) ends.
    assert_eq!((r.server.presentation.module_change, r.server.presentation.move_to_module), (0, 0));
    assert_eq!(r.server.clock.world_time().unwrap(), world_kept);
    assert!(r.server.movies.load_playing);
    let pc = *r.server.party.creatures.first().unwrap();
    assert!(matches!(r.engine_call("IsMoviePlaying", &[], pc), Answer::Push(v) if v == [Value::Int(1)]));
    let q = r.server.movies.take().unwrap();
    let Server { movies, clock, .. } = &mut r.server;
    movies.finish(q.source, 9_000_000, clock);
    assert_eq!(r.server.clock.paused, paused_before);
    assert_eq!(r.server.clock.world_time().unwrap(), world_kept, "the load movies' time is not the world's");
    r.frame(33_333, &mut lenient);
    assert_ne!(r.server.clock.world_time().unwrap(), world_kept, "the clock runs again");
}

/// A door's transition takes the same path: its second event sets with
/// the module and the LinkedTo, and MainLoop hands the move over in that frame
/// (event_handlers.rs's tests walk into 201TEL's door; this one sets the flag as the handler does).
/// A module that isn't in MODULES: moves nothing.
#[test]
fn a_missing_module_moves_nothing() {
    let Some(game) = game() else { return };
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::new_game(&game, "001ebo", &bic(&game), 0).expect("the new game starts"), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    let pc = *r.server.party.creatures.first().unwrap();
    let mut args = vec![s("nosuchmodule"), s("wp")];
    args.extend(["", "", "", "", "", ""].map(s));
    r.engine_call("StartNewModule", &args, pc);
    r.frame(33_333, &mut lenient);
    let log = tsl_sim::module_change::take_log(&mut r);
    line(&log, "MODULES:nosuchmodule.mod not there");
    line(&log, "MODULES:nosuchmodule.rim not there");
    line(&log, "StartNewModule answered 0");
    assert!(r.transitions.is_empty());
    let p = &r.server.presentation;
    assert_eq!((p.move_to_module, p.module_change), (0, 0));
    assert!(!log.iter().any(|l| l.contains("DoPCAutosave")), "{log:?}");
}

/// The galaxy map's travel: Accept runs k_sup_galaxymap ( for OBJECT_INVALID
/// gui_galaxy.rs) for the selected planet; its StartNewModule takes the same path, and from a save
/// the move enters the module the script names with the party.
#[test]
fn the_galaxy_maps_travel_reaches_the_module_change() {
    let Some(game) = game() else { return };
    let save = std::env::var_os("TSL_TEST_SAVES").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }.into()).join("301NAR-party");
    if !save.is_dir() {
        eprintln!("no 301NAR-party test save; skipped");
        return;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    // Korriban (3): available and selectable on this save (gui_trade.rs's galaxy tests). The
    // script travels by StartNewModule only in its story branches; Dxun's start (401DXN_STARTED 1)
    // is one: StartNewModule("003EBO", "WP_PC_WALK_MAP") after the movie queue.
    tsl_sim::galaxy::select_planet(&mut r, 3);
    assert_eq!(tsl_sim::galaxy::selected_planet(&mut r), 3);
    assert!(r.server.globals.set(b"401DXN_STARTED", Kind::Number, 1));
    tsl_sim::module_change::take_log(&mut r);
    let ran = r.run_script(b"k_sup_galaxymap", 0x7f00_0000, &mut lenient);
    assert!(matches!(ran, Some(Ok(()))), "{ran:?}");
    let p = &r.server.presentation;
    assert_eq!(p.move_to_module, 1, "k_sup_galaxymap called StartNewModule");
    let (module, waypoint) = (p.module.clone(), p.waypoint.clone());
    assert_eq!((module.as_str(), waypoint.as_str()), ("003EBO", "WP_PC_WALK_MAP"));
    assert_eq!(r.server.globals.get(b"401DXN_STARTED", Kind::Number), 2);
    r.frame(33_333, &mut lenient);
    let log = tsl_sim::module_change::take_log(&mut r);
    eprintln!("{}", log.join("\n"));
    let expected = Destination::of(waypoint.as_bytes(), module.as_bytes()).unwrap();
    assert_eq!(r.transitions, std::slice::from_ref(&expected));
    line(&log, "DoPCAutosave(");
    let party = r.server.party.creatures.len();
    let d = r.transitions.drain(..).next_back().unwrap();
    let start = (!d.tag.is_empty()).then_some(d.tag.as_slice());
    r.server.enter_module_at(&save, &d.module, start).expect("the move from the save");
    // The party came along (the Ebon Hawk's own scripts may then take members out of it).
    assert_eq!(r.server.party.creatures.len(), party, "the party came along");
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    eprintln!("after 003ebo's load events: {} in the party", r.server.party.creatures.len());
    assert!(r.server.module.name.eq_ignore_ascii_case(&d.module), "{} for {}", r.server.module.name, d.module);
    // The player at the waypoint the script named, when the module has it.
    let waypoints: Vec<[f32; 3]> = r
        .server
        .area
        .as_ref()
        .unwrap()
        .things()
        .filter_map(|t| match t {
            tsl_sim::Thing::Waypoint(w) if w.object.tag.eq_ignore_ascii_case(&d.tag) => Some(w.object.position()),
            _ => None,
        })
        .collect();
    if let Some(w) = waypoints.first() {
        let at = player_at(&r);
        let dist = ((at[0] - w[0]).powi(2) + (at[1] - w[1]).powi(2)).sqrt();
        assert!(dist < 2.0, "the player at {at:?}, the waypoint at {w:?}");
    }
}
