use std::path::PathBuf;

use glam::Vec3;
use tsl_render::area::Area;
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};
use tsl_render::scene::Scene;

fn install() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install)?;
    if dir.join("chitin.key").is_file() {
        Some(dir)
    } else {
        eprintln!("no KOTOR II install (set TSL_DIR): skipped");
        None
    }
}

fn load(module: &str) -> Option<Scene> {
    let root = install()?;
    let mut res = Resources::new(&root, Some(module), DEFAULT_TEXTURE_PACK).unwrap();
    let area = Area::load(&mut res, module, true).unwrap();
    Some(Scene::build(&mut res, &area, 0.0))
}

fn room(scene: &Scene, name: &str) -> usize {
    scene.light_rooms.names.iter().position(|n| n.eq_ignore_ascii_case(name)).unwrap_or_else(|| panic!("no room {name}"))
}

/// A room Gob's radius is its whole model's sphere times 1.35, not its kept "<model>a"
/// subtree's: NewCAurObject's Gob::Animate(0) computes it before flattens the room.
/// The game's recorded radii (151HAR_8000, 901MAL_8000, 601DAN_3000 "room" records).
#[test]
fn room_gobs_take_the_whole_models_sphere() {
    for (module, cases) in [
        ("151har", &[("151har13", 24.361f32), ("151har16", 24.332), ("151har02", 31.527), ("151har12", 30.500)][..]),
        ("901mal", &[("901malc", 99.775), ("901mala", 254.689)][..]),
        ("601dan", &[("601danj", 200.746), ("601dana", 361.083)][..]),
    ] {
        let Some(scene) = load(module) else { return };
        for &(name, game) in cases {
            let i = scene.light_rooms.rooms[room(&scene, name)];
            let (_, radius) = scene.gob_place(i);
            assert!((radius - game).abs() < 0.0006, "{name}: {radius} against the game's {game}");
        }
    }
}

/// The candidates of 101PER's current room 101per2a (#65): the game's list holds 46 entries, 45
/// lights. The three radius-2 lights near 101peraw are Gob lights filed by the room boxes that
/// Scene::virtual method grows from the static parts (the MDL header's box, -5..5 for every room
/// model, filed them elsewhere), and the three far lights the old boxes let in are not there.
#[test]
fn the_101per_candidates_are_the_games() {
    let Some(mut scene) = load("101per") else { return };
    assert!(scene.shadow_focus.is_none());
    scene.light_rooms.current = Some(room(&scene, "101per2a"));
    let cands = scene.light_candidates();
    let has = |p: [f32; 3]| cands.iter().any(|c| (c.position - Vec3::from(p)).length() < 0.01);
    for p in [[1.949_452_2, -4.531_159, 9.786_491], [0.352_281_5, -5.088_808_5, 9.785_994], [0.560_629_55, -6.452_092, 9.786_49], [-4.429_802, 15.7353, 11.7561]] {
        assert!(has(p), "{p:?} is a game candidate");
    }
    for p in [[46.00, -54.77, 10.27], [65.93, -14.99, 10.50], [70.25, -15.02, 10.50]] {
        assert!(!cands.iter().any(|c| (c.position - Vec3::from(p)).length() < 0.02), "{p:?} is not");
    }
    assert_eq!(cands.len(), 45);
}

/// 901MAL's current room 901malc (#11): 144 entries in the game's list, 93 lights; the room Gobs'
/// static lights come in as Gob lights too (filed by position), which the old rule left out (58).
/// The sets are the same but for one light at the origin whose radius is 20 in the capture and 0
/// in a scene built at time 0 (a keyed radius): the same light, so the count is the game's.
#[test]
fn the_901mal_candidates_count_the_room_gobs_lights() {
    let Some(mut scene) = load("901mal") else { return };
    scene.light_rooms.current = Some(room(&scene, "901malc"));
    assert_eq!(scene.light_candidates().len(), 93);
}
