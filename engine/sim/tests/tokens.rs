//! The talk table's tokens in the simulation (sim/src/tokens.rs over tsl-dialogue's tokens.rs):
//! StringTokens.2da as CTlkTable::OpenFile reads it, CSWTlkTable::GetTokenValue's cases over the
//! 001EBO test save's player, SetCustomToken's numbers, the custom tokens a module change clears
//! and a module come back to restores, and a line's reading time with its tokens. Needs the
//! install and the 001EBO test save (TSL_GAME_DIR, TSL_TEST_SAVES, or their usual places);
//! skipped without them.

use std::path::PathBuf;

use tsl_nwscript::vm::Value;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::loc::Talk;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn loaded() -> Option<(Runner, PathBuf, PathBuf)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("001EBO");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 001EBO test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some((r, game, save))
}

fn parse(r: &mut Runner, text: &str) -> String {
    tsl_dialogue::text::display(&tsl_sim::tokens::parse_for_dialogue(r, text.as_bytes()))
}

fn tlk(game: &std::path::Path, strref: u32) -> String {
    let talk = tsl_world::talk::TalkTable::new(std::fs::read(game.join("dialog.tlk")).unwrap(), None);
    tsl_dialogue::text::display(&talk.fetch(strref, 0))
}

/// The install's StringTokens.2da: 128 rows, sorted by their names' hash; the names ParseStr finds
/// with their action codes and strrefs as the file has them.
#[test]
fn the_table_is_string_tokens_2da() {
    let Some((r, _, _)) = loaded() else { return };
    let t = &r.server.tokens;
    assert_eq!(t.named.len(), 128);
    assert!(t.named.windows(2).all(|w| w[0].hash <= w[1].hash));
    let get = |name: &str| t.named[t.find(name.as_bytes()).unwrap_or_else(|| panic!("{name}"))].clone();
    assert_eq!((get("FullName").action, get("FirstName").action, get("LastName").action, get("PlayerName").action), (2, 3, 4, 23));
    assert_eq!((get("Boy/Girl").action, get("Boy/Girl").strrefs), (1, [32081, 32083, -1, -1]));
    assert_eq!((get("Sir/Madam").strrefs[0], get("Sir/Madam").strrefs[1]), (32105, 32107));
    assert_eq!((get("abutton").action, get("abutton").default), (24, 16));
    assert_eq!((get("BountyValue").action, get("StartCheck").action, get("/Start").action), (27, 20, 22));
    assert_eq!(t.find(b"fullname"), None, "case matters");
}

/// GetTokenValue over the save's player: the party table's name and its halves, the gender words
/// by the player's gender, its race's ConverName, its first class's Name and level.
#[test]
fn the_players_tokens() {
    let Some((mut r, game, _)) = loaded() else { return };
    let name = r.server.party.table.as_ref().unwrap().pc_name.clone();
    assert!(!name.is_empty());
    assert_eq!(parse(&mut r, "<FullName>"), name);
    assert_eq!(parse(&mut r, "<PlayerName>"), name);
    let (first, last) = match name.split_once(' ') {
        Some((f, l)) if !l.is_empty() => (f.to_string(), l.to_string()),
        Some((f, _)) => (f.to_string(), name.clone()),
        None => (name.clone(), name.clone()),
    };
    assert_eq!(parse(&mut r, "<FirstName>|<LastName>"), format!("{first}|{last}"));
    let pc = tsl_sim::dialogue::player_creature(&r);
    let c = r.server.area.as_ref().unwrap().creature(tsl_world::ObjectId(pc)).unwrap().data.clone();
    let female = c.stats.gender == 1;
    assert_eq!(parse(&mut r, "Yes, <Sir/Madam>."), format!("Yes, {}.", tlk(&game, if female { 32107 } else { 32105 })));
    let races = tsl_world::c2da::C2da::load(&r.server.resman.read("racialtypes", tsl_formats::ResType(2017)).unwrap().unwrap()).unwrap();
    let conver = races.int_entry(c.stats.race as i32, b"ConverName").0.unwrap();
    assert_eq!(parse(&mut r, "<Race>"), tlk(&game, conver as u32));
    let slot = &c.stats.rules.classes[0];
    let classes = tsl_world::c2da::C2da::load(&r.server.resman.read("classes", tsl_formats::ResType(2017)).unwrap().unwrap()).unwrap();
    let class_name = classes.int_entry(slot.class as i32, b"Name").0.unwrap();
    assert_eq!(parse(&mut r, "<Class> <Level>"), format!("{} {}", tlk(&game, class_name as u32), slot.level));
    eprintln!("{}", parse(&mut r, "<FullName> / <FirstName> / <LastName> / <Sir/Madam> <boy/girl> / <Race> <race> <Subrace> / <Class> <class> <Level> / <Good/Evil> / <GameYear>-<GameMonth> <GameTime>h <QuarterDay> / <BountyValue>"));
    // No case for Lawful/Chaotic: the value stays unrecognized.
    assert_eq!(parse(&mut r, "<Lawful/Chaotic>"), "<UNRECOGNIZED TOKEN>");
}

/// SetCustomToken: a number above 9 is set; 0 to 9 aren't. UnloadModule clears
/// them; a module left and come back to gets its Mod_Tokens (those above 9) back.
#[test]
fn custom_tokens_and_module_changes() {
    let Some((mut r, _, save)) = loaded() else { return };
    let me = tsl_sim::dialogue::player_creature(&r);
    for (n, text) in [(9, "nine"), (10, "ten"), (42, "forty-two")] {
        assert!(matches!(r.engine_call("SetCustomToken", &[Value::Int(n), Value::String(text.into())], me), Answer::Push(_)));
    }
    assert_eq!(parse(&mut r, "[<CUSTOM9>] [<CUSTOM10>] [<CUSTOM42>]"), "[<UNRECOGNIZED TOKEN>] [ten] [forty-two]");
    // The module is left (its state kept with its tokens above 9) and another entered: cleared.
    r.server.enter_module(&save, "101PER").unwrap();
    assert!(r.server.tokens.custom.is_empty(), "UnloadModule's ClearCustomTokens");
    assert_eq!(parse(&mut r, "<CUSTOM10>"), "<UNRECOGNIZED TOKEN>");
    // The table itself stays.
    assert_eq!(r.server.tokens.named.len(), 128);
    // Back to 001EBO: its Module.ifo gives them back.
    r.server.enter_module(&save, "001EBO").unwrap();
    assert_eq!(parse(&mut r, "<CUSTOM10> <CUSTOM42>"), "ten forty-two");
}

/// A line's reading time counts its tokens' values: "<FullName>" reads as the
/// player's name, not as the 20 characters of "<UNRECOGNIZED TOKEN>".
#[test]
fn the_reading_time_counts_the_name() {
    let Some((mut r, _, _)) = loaded() else { return };
    let name = r.server.party.table.as_ref().unwrap().pc_name.clone();
    let line = "Welcome, <FullName>.";
    let parsed = tsl_sim::tokens::parse_for_dialogue(&mut r, line.as_bytes());
    assert_eq!(tsl_dialogue::text::display(&parsed), format!("Welcome, {name}."));
    let seconds = tsl_dialogue::timing::reading_seconds(&parsed);
    assert_eq!(seconds.to_bits(), tsl_dialogue::timing::reading_seconds(format!("Welcome, {name}.").as_bytes()).to_bits());
    assert_ne!(seconds.to_bits(), tsl_dialogue::timing::reading_seconds(b"Welcome, <UNRECOGNIZED TOKEN>.").to_bits());
}

/// SaveModuleIFOStart writes the custom tokens above 9 into Module.ifo's Mod_Tokens and
/// LoadModuleStart sets them again: the module the party is in from the talk table, a module it
/// left from what leaving it kept. The 201TEL test save: token 31 set in 201TEL, the party taken
/// into 202TEL, token 55 set there; the game saved (into a scratch folder) and loaded again.
#[test]
fn custom_tokens_go_into_the_saved_modules() {
    use tsl_world::save::env::{GameEnv, WriteOptions};
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("201TEL");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 201TEL test save; skipped");
        return;
    }
    let env = GameEnv::open(&game).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    let me = tsl_sim::dialogue::player_creature(&r);
    let set = |r: &mut Runner, n: i32, text: &str| assert!(matches!(r.engine_call("SetCustomToken", &[Value::Int(n), Value::String(text.into())], me), Answer::Push(_)));
    set(&mut r, 31, "left behind");
    r.server.enter_module_at(&save, "202TEL", Some(b"from_201tel")).unwrap();
    r.scripts.clear();
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    assert_eq!(parse(&mut r, "<CUSTOM31>"), "<UNRECOGNIZED TOKEN>", "UnloadModule cleared it");
    let me = tsl_sim::dialogue::player_creature(&r);
    assert!(matches!(r.engine_call("SetCustomToken", &[Value::Int(55), Value::String("here".into())], me), Answer::Push(_)));
    let mut saved = env.load(&save).unwrap();
    r.server.save_game(&mut saved, &env.res, &env.talk, None).expect("saves");
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target").join("save-game-tests").join("tokens");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let out = out.join("000005 - Game4");
    env.write(&mut saved, &out, &WriteOptions { overwrite: true, ..WriteOptions::default() }).expect("written");
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut second = Runner::new(Server::load_save(&game, &out).expect("the written save loads"), defs);
    assert_eq!(parse(&mut second, "<CUSTOM55> <CUSTOM31>"), "here <UNRECOGNIZED TOKEN>", "202TEL's own");
    second.server.enter_module_at(&out, "201TEL", None).unwrap();
    assert_eq!(parse(&mut second, "<CUSTOM55> <CUSTOM31>"), "<UNRECOGNIZED TOKEN> left behind", "201TEL's, from its saved state");
}
