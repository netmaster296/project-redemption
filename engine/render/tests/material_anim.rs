//! Animated material controllers on the real install's Harbinger (151har02's animloops key the red
//! panels' self-illumination; src/material_anim.rs). Skipped without a KOTOR II install.

use std::path::PathBuf;

use glam::Vec3;
use tsl_render::area::Area;
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};
use tsl_render::scene::Scene;
use tsl_render::scene_state::{State, apply};

fn install() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install)?;
    dir.join("chitin.key").is_file().then_some(dir)
}

fn scene_at(time: f32) -> Option<Scene> {
    let root = install()?;
    let mut res = Resources::new(&root, Some("151har"), DEFAULT_TEXTURE_PACK).unwrap();
    let area = Area::load(&mut res, "151har", true).unwrap();
    Some(Scene::build(&mut res, &area, time))
}

/// The self-illumination of 151har02's `Aniamted_lights` (HAR_Lt02, the red panels).
fn panel(scene: &Scene) -> Vec3 {
    let item = scene
        .items
        .iter()
        .find(|i| i.name == "Aniamted_lights" && scene.instances[i.instance].placed.model.eq_ignore_ascii_case("151har02"))
        .expect("151har02's Aniamted_lights");
    item.material.self_illum
}

/// 151har02's animloop2 keys Aniamted_lights' controller 100 at 1.1667 s (0.177451), 1.3333 s (1) and
/// 2.6667 s (1), read from override/151har02.mdl; animloop1 keys it 1 / 0.177451 / 1 / 1 at 0, 1.5,
/// 1.6667 and 3 s. LoadArea's PlayAnimation(flag 8) puts animloop1, 2, 3 in the channel array as
/// [3, 2, 1] and Gob::Animate walks it from the end, so animloop2 is applied after animloop1 and
/// decides the node where it keys it (first key before 1.1667, last after 2.6667): the panel is dim
/// until 1.17 s of each 3 s loop and lit from 1.33 s. The game's captures agree: dim at 3 s (loop
/// time 0.6 with the area's lead), lit at 8 s.
#[test]
fn the_red_panels_follow_the_room_clock() {
    let Some(mut scene) = scene_at(0.0) else { return };
    let dim = 0.177451f32;
    for (clock, want) in [(0.5, dim), (1.0, dim), (1.25, dim + (1.0 - dim) * 0.5), (2.0, 1.0), (2.99, 1.0), (3.5, dim), (4.25, dim + (1.0 - dim) * 0.5), (8.0, 1.0)] {
        scene.set_room_clock(clock);
        let got = panel(&scene);
        assert!((got - Vec3::splat(want)).abs().max_element() < 2e-4, "clock {clock}: {got} want {want}");
    }
}

/// --time reaches the same value as the clock: a scene built at 8 s has the panel lit, at 3.5 s dim.
#[test]
fn a_scene_built_at_a_time_has_that_phase() {
    let Some(lit) = scene_at(8.0) else { return };
    let Some(dim) = scene_at(3.5) else { return };
    assert!((panel(&lit) - Vec3::ONE).abs().max_element() < 1e-4);
    assert!((panel(&dim) - Vec3::splat(0.177451)).abs().max_element() < 2e-4);
}

/// A sidecar's room Gob channels set the clock (--state), and the channels' order is the game's
/// application order: both loops at 1.1 s of their loop, animloop1 alone would give 0.397
/// (1 - 0.822549 * 1.1 / 1.5), animloop2 (applied after it) gives its first key.
#[test]
fn the_states_room_clock_phases_the_panels() {
    let Some(mut scene) = scene_at(0.0) else { return };
    let json = r#"{"module": "151HAR", "ms": 3000, "scene_version": 1, "creatures": [], "placeables": [],
      "rooms": [{"index": 1, "name": "151har02", "gob": {"position": [0, 0, 0], "orientation": [1, 0, 0, 0],
        "channels": [{"name": "animloop2", "time": 1.1, "length": 3, "speed": 1, "flags": 8, "weight": 1, "transition": 0.25},
                     {"name": "animloop1", "time": 1.1, "length": 3, "speed": 1, "flags": 8, "weight": 1, "transition": 0.25}]}}]}"#;
    let state = State::parse(json).unwrap().expect("a state");
    let report = apply(&mut scene, &state, &|_| None);
    assert_eq!(report.rooms_clocked, 1, "{:?}", report.lines);
    let got = panel(&scene);
    assert!((got - Vec3::splat(0.177451)).abs().max_element() < 2e-4, "{got}");
    // The same clock with animloop1 alone: 0.397.
    let json = json.replace("\"animloop2\"", "\"animloop3\"");
    let mut scene = scene_at(0.0).unwrap();
    let state = State::parse(&json).unwrap().expect("a state");
    apply(&mut scene, &state, &|_| None);
    let got = panel(&scene);
    assert!((got - Vec3::splat(1.0 - (1.0 - 0.177451) * 1.1 / 1.5)).abs().max_element() < 2e-4, "{got}");
}

/// Alpha (controller 132): 851nih52's explosions02 (Nihilus' ship, the space battle outside) keys it
/// 0, 1, 1, 0 at 4.3, 4.6333, 4.9667 and 5.3 s and again at 25.3..26.3 s of its 50 s loop (read from
/// the MDL); it rests at 0.
#[test]
fn alpha_keys_fade_the_explosions_in_and_out() {
    let Some(root) = install() else { return };
    let mut res = Resources::new(&root, Some("851nih"), DEFAULT_TEXTURE_PACK).unwrap();
    let area = Area::load(&mut res, "851nih", true).unwrap();
    let mut scene = Scene::build(&mut res, &area, 0.0);
    let alpha = |scene: &Scene| {
        let item = scene
            .items
            .iter()
            .find(|i| i.name.eq_ignore_ascii_case("explosions02") && scene.instances[i.instance].placed.model.eq_ignore_ascii_case("851nih52"))
            .expect("explosions02");
        item.material.alpha
    };
    for (clock, want) in [(0.0, 0.0), (4.3 + 0.3333333 / 2.0, 0.5), (4.8, 1.0), (10.0, 0.0), (25.3 + 0.3333 * 0.25, 0.25), (50.0 + 4.8, 1.0)] {
        scene.set_room_clock(clock);
        let a = alpha(&scene);
        assert!((a - want).abs() < 2e-3, "clock {clock}: alpha {a} want {want}");
    }
}

/// 301nara has no "301naraa" node: static parts, lit by the static list (affect-dynamic lights only,
/// of which the module has none), so the LPlites ledge panel is its self-illumination alone, 231/255
/// (the game's brightest panel pixel is 222 = 245 * 0.906). With the room's own lights it clamped to 1.
#[test]
fn a_flat_part_of_a_static_room_has_no_room_lights() {
    let Some(root) = install() else { return };
    let mut res = Resources::new(&root, Some("301nar"), DEFAULT_TEXTURE_PACK).unwrap();
    let area = Area::load(&mut res, "301nar", true).unwrap();
    let scene = Scene::build(&mut res, &area, 0.0);
    let item = scene.items.iter().find(|i| i.name == "LPlites" && scene.instances[i.instance].placed.model.eq_ignore_ascii_case("301nara")).expect("LPlites");
    assert!(!scene.instances[item.instance].gob_node);
    assert!(item.material.lightmap.is_none());
    assert!((item.material.self_illum.x - 231.0 / 255.0).abs() < 1e-5);
    assert!(scene.lights_for(item, Vec3::new(-110.0, 30.0, 12.0), 3.0).is_empty());
    // The room has lights of its own (redemption used to give them to the panel).
    assert!(scene.lights.iter().any(|l| l.owner == item.instance && l.radius > 0.0), "the room has its own lights");
}
