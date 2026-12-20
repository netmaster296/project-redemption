use std::path::PathBuf;

use tsl_nwscript::vm::Value;
use tsl_sim::galaxy::*;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<Runner> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("301NAR-party");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 301NAR-party test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some(r)
}

fn int(r: &mut Runner, name: &str, args: &[i32]) -> i32 {
    let args: Vec<Value> = args.iter().map(|&v| Value::Int(v)).collect();
    match r.engine_call(name, &args, 0x7f00_0000) {
        Answer::Push(v) => match v.as_slice() {
            [Value::Int(x)] => *x,
            other => panic!("{name}: {other:?}"),
        },
        _ => panic!("{name} not answered"),
    }
}

fn set(r: &mut Runner, name: &str, args: &[i32]) {
    let args: Vec<Value> = args.iter().map(|&v| Value::Int(v)).collect();
    assert!(matches!(r.engine_call(name, &args, 0x7f00_0000), Answer::Push(v) if v.is_empty()), "{name}");
}

#[test]
fn the_planet_routines_read_the_saves_mask_halves() {
    let Some(mut r) = runner() else { return };
    let map = r.server.party.table.as_ref().unwrap().galaxy_map.expect("the save has a galaxy map");
    assert_eq!(map.points, 16);
    for planet in 0..16 {
        assert_eq!(int(&mut r, "GetPlanetAvailable", &[planet]), (map.planets >> planet & 1) as i32, "available {planet}");
        assert_eq!(int(&mut r, "GetPlanetSelectable", &[planet]), (map.planets >> (planet + 16) & 1) as i32, "selectable {planet}");
    }
    assert_eq!(int(&mut r, "GetSelectedPlanet", &[]), map.selected as i32);
    for planet in [16, 17, -1, i32::MIN, i32::MAX] {
        assert_eq!((int(&mut r, "GetPlanetAvailable", &[planet]), int(&mut r, "GetPlanetSelectable", &[planet])), (0, 0), "{planet}");
    }
}

#[test]
fn the_setters_store_the_dword_and_the_saver_reads_it_as_a_bit() {
    let Some(mut r) = runner() else { return };
    let before = r.server.party.table.as_ref().unwrap().galaxy_map.unwrap();
    // SetPlanetAvailable(planet, value) and SetPlanetSelectable(planet, value): the planet is the first argument.
    set(&mut r, "SetPlanetAvailable", &[12, 1]);
    set(&mut r, "SetPlanetSelectable", &[12, 7]);
    // The dword is stored as it is; the mask has a bit for any non-zero one.
    assert_eq!((int(&mut r, "GetPlanetAvailable", &[12]), int(&mut r, "GetPlanetSelectable", &[12])), (1, 1));
    let after = r.server.party.table.as_ref().unwrap().galaxy_map.unwrap();
    assert_eq!(after.planets, before.planets | 1 << 12 | 1 << 28);
    assert_eq!(after.selected, before.selected, "no other field moved");
    // Out of range writes nothing.
    set(&mut r, "SetPlanetAvailable", &[16, 1]);
    set(&mut r, "SetPlanetAvailable", &[-1, 1]);
    assert_eq!(r.server.party.table.as_ref().unwrap().galaxy_map.unwrap(), after);
    set(&mut r, "SetPlanetAvailable", &[12, 0]);
    assert_eq!(int(&mut r, "GetPlanetAvailable", &[12]), 0);
}

#[test]
fn the_screens_requests_reach_the_client() {
    let Some(mut r) = runner() else { return };
    assert!(matches!(r.engine_call("ShowGalaxyMap", &[Value::Int(6)], 0x7f00_0000), Answer::Push(v) if v.is_empty()));
    assert_eq!(take_galaxy_opens(&mut r), vec![6]);
    assert!(take_galaxy_opens(&mut r).is_empty());
    let all = [Value::String("k_exit".into()), Value::Int(3), Value::Int(5), Value::Int(1)];
    assert!(matches!(r.engine_call("ShowPartySelectionGUI", &all, 0x7f00_0000), Answer::Push(v) if v.is_empty()));
    // Defaults the handler keeps for the arguments not given (it pops the NPCs only past two arguments, the cancel past three).
    let one = [Value::String(String::new())];
    r.engine_call("ShowPartySelectionGUI", &one, 0x7f00_0000);
    let two = [Value::String("x".into()), Value::Int(4)];
    r.engine_call("ShowPartySelectionGUI", &two, 0x7f00_0000);
    assert_eq!(
        take_party_selection_opens(&mut r),
        vec![
            PartySelectionOpen { exit_script: "k_exit".into(), forced: [3, 5], can_cancel: true },
            PartySelectionOpen { exit_script: String::new(), forced: [-1, -1], can_cancel: false },
            PartySelectionOpen { exit_script: "x".into(), forced: [-1, -1], can_cancel: false },
        ]
    );
}
