use std::path::PathBuf;

use tsl_formats::save::Save;
use tsl_render::area::{Area, Lighting};
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};

/// At night the distances and colour are the Moon's, but the scene's fog switch is SunFogOn's:
/// LoadArea passes message field (SunFogOn) to Scene::virtual method whatever the hour.
#[test]
fn night_fog_takes_the_moons_values_and_the_suns_switch() {
    let l = Lighting {
        is_night: true,
        sun_fog_on: true,
        moon_fog_on: false,
        sun_fog_near: 1.0,
        sun_fog_far: 175.0,
        moon_fog_near: 5.0,
        moon_fog_far: 90.0,
        moon_fog_colour: [0.25, 0.5, 0.75],
        ..Lighting::default()
    };
    let a = l.active();
    assert!(a.fog_on);
    assert_eq!((a.fog_near, a.fog_far), (5.0, 90.0));
    assert_eq!(a.fog_colour, [0.25, 0.5, 0.75]);
    let day = Lighting { is_night: false, ..l.clone() }.active();
    assert_eq!((day.fog_near, day.fog_far), (1.0, 175.0));
    let off = Lighting { is_night: true, sun_fog_on: false, moon_fog_on: true, ..l }.active();
    assert!(!off.fog_on);
}

/// 601DAN's save holds an .are with fog 50..300; the install's has 25..200 and the game used the
/// save's (a live capture matched only with it).
#[test]
fn the_save_s_own_are_wins_over_the_install_s() {
    let Some(root) = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install) else { return };
    let save = PathBuf::from("__REDEMPTION_TEST_SAVES__/601DAN");
    if !root.join("chitin.key").is_file() || !save.is_dir() {
        eprintln!("no install or test save: skipped");
        return;
    }
    let mut res = Resources::new(&root, Some("601dan"), DEFAULT_TEXTURE_PACK).unwrap();
    let install = Area::load(&mut res, "601dan", false).unwrap().lighting;
    assert_eq!((install.sun_fog_near, install.sun_fog_far), (25.0, 200.0));
    res.mount_save(&Save::open(&save).unwrap());
    let saved = Area::load(&mut res, "601dan", false).unwrap().lighting;
    assert_eq!((saved.sun_fog_near, saved.sun_fog_far), (50.0, 300.0));
}
