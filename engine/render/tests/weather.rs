//! The client's weather over the real install (TSL_DIR, or the Steam install; skipped without
//! one): Dxun's rain Gobs ring the camera and wrap their drops into its 10 x 10 m box, its
//! DisableWeather rooms delete them, the 6000 ms ramp re-makes the lightning Gob each frame (a
//! flash then lasts one frame), and Malachor's lightning without rain never shows a flash.

use std::path::PathBuf;

use glam::{Quat, Vec3};
use tsl_render::area::Area;
use tsl_render::camera::Camera;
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

fn load(module: &str) -> Option<(Resources, Area, Scene)> {
    let root = install()?;
    let mut res = Resources::new(&root, Some(module), DEFAULT_TEXTURE_PACK).unwrap();
    let area = Area::load(&mut res, module, false).unwrap();
    let scene = Scene::build(&mut res, &area, 0.0);
    Some((res, area, scene))
}

/// 401DXN's capture camera (still-401dxn-grass, 8000 ms).
fn dxn_camera() -> Camera {
    Camera::from_game(Vec3::new(-120.36433, -140.77568, 44.961227), 0.18422586, 0.15458384, -0.6239228, -0.74356234)
}

/// The rain's drops: position and age.
fn rain_particles(scene: &Scene) -> Vec<(Vec3, f32)> {
    scene
        .emitters
        .iter()
        .filter(|e| scene.instances[e.instance].placed.model == "fx_rain")
        .flat_map(|e| e.emitter.particles.iter().map(|p| (p.pos, p.age)))
        .collect()
}

#[test]
fn dxn_rain_rings_the_camera() {
    let Some((_, _, mut scene)) = load("401dxn") else { return };
    let w = scene.weather.as_mut().expect("401DXN has weather");
    assert_eq!((w.settings.chance_rain, w.settings.chance_snow, w.settings.chance_lightning, w.settings.wind_power), (100, 0, 100, 1));
    w.hold_lightning = true;
    // The save's state (CurrentWeather 1, WeatherStarted 1).
    w.restore(1, true);
    let camera = dxn_camera();
    scene.set_view(camera.position, camera.orientation());
    // Frame 1: the ramp's power is 0 (the setter deletes); frame 2 makes the six.
    let t = scene.time;
    scene.update(t + 1.0 / 30.0);
    assert_eq!(scene.weather.as_ref().unwrap().made, None);
    scene.update(t + 2.0 / 30.0);
    assert_eq!(scene.weather.as_ref().unwrap().made, Some(1));
    for i in 1..=60 {
        scene.update(t + (2 + i) as f32 / 30.0);
    }
    let drops = rain_particles(&scene);
    // Six emitters of birthrate 150 (± 25) living 0.75 s: about 675.
    assert!((450..900).contains(&drops.len()), "{} drops", drops.len());
    // The move wraps them; drops born this frame (after the move, on the 6 x 6 m square about
    // their emitter) wait for the next.
    let mut outside_new = 0;
    for (p, age) in &drops {
        let d = *p - camera.position;
        let inside = d.x >= -5.0 && d.x <= 5.0 && d.y >= -5.0 && d.y <= 5.0;
        if *age > 0.0 {
            assert!(inside, "a drop {age} s old outside the box: {d}");
        } else if !inside {
            outside_new += 1;
        }
    }
    assert!(outside_new > 0, "the square about the side emitters reaches past the box");
    // Every drop falls (7 ± 1 m/s down from feet + 4 or + 9; feet: the camera here).
    let feet_z = camera.position.z;
    let (lo, hi) = drops.iter().fold((f32::MAX, f32::MIN), |(lo, hi), (p, _)| (lo.min(p.z - feet_z), hi.max(p.z - feet_z)));
    // Up to 0.75 s (and the frame before chkParticleLife removes it) at up to 7.99 m/s.
    assert!(hi < 9.0 + 0.1 && lo > 4.0 - 7.99 * (0.75 + 1.0 / 30.0) - 0.01, "drops from {lo} to {hi} about the feet");
}

#[test]
fn dxn_disable_weather_rooms_delete_the_rain() {
    let Some((_, area, mut scene)) = load("401dxn") else { return };
    let w = scene.weather.as_mut().unwrap();
    w.hold_lightning = true;
    w.restore(1, true);
    let disabled: Vec<String> = w.settings.rooms.iter().filter(|(_, d)| *d).map(|(n, _)| n.clone()).collect();
    assert_eq!(disabled, ["401dxng", "401dxni"]);
    // A point on 401dxng's walkmesh.
    let walk = tsl_render::walk::load(&mut Resources::new(&install().unwrap(), Some("401dxn"), DEFAULT_TEXTURE_PACK).unwrap(), &area.layout).unwrap();
    let room = area.layout.rooms.iter().position(|r| r.model.as_str().eq_ignore_ascii_case("401dxng")).unwrap();
    let mesh = walk.rooms[room].walkmesh.as_ref().unwrap();
    let inside = mesh
        .faces
        .iter()
        .map(|f| (Vec3::from(mesh.vertices[f[0] as usize]) + Vec3::from(mesh.vertices[f[1] as usize]) + Vec3::from(mesh.vertices[f[2] as usize])) / 3.0)
        .find(|c| tsl_walkmesh::room_index(&walk, c.to_array(), false).ok() == Some(room as i32))
        .expect("a point of 401dxng");
    assert!(scene.weather.as_ref().unwrap().room_disabled(inside));
    let camera = dxn_camera();
    scene.set_view(camera.position, camera.orientation());
    let t = scene.time;
    // Past the 6000 ms ramp (whose setter calls, outside the room check, would make the Gobs
    // again in the same frame).
    for i in 1..=200 {
        scene.update(t + i as f32 / 30.0);
    }
    assert_eq!(scene.weather.as_ref().unwrap().made, Some(1));
    // The player (the shadow focus) steps into 401dxng: the setter with power 0 deletes.
    let player = 0;
    scene.instances[player].base = glam::Mat4::from_translation(inside);
    scene.shadow_focus = Some(player);
    scene.update(t + 201.0 / 30.0);
    let w = scene.weather.as_ref().unwrap();
    assert_eq!((w.made, w.lightning_made, w.shown), (None, false, 0));
    assert!(rain_particles(&scene).is_empty());
}

/// Runs `seconds` of frames with the lightning on; for each frame whether a flash lit.
fn flashes(scene: &mut Scene, seconds: f32) -> Vec<bool> {
    let t = scene.time;
    let frames = (seconds * 30.0) as usize;
    (1..=frames)
        .map(|i| {
            scene.update(t + i as f32 / 30.0);
            scene.weather.as_ref().unwrap().flashing()
        })
        .collect()
}

/// The longest run of frames with a flash.
fn longest(f: &[bool]) -> usize {
    f.split(|&x| !x).map(<[bool]>::len).max().unwrap_or(0)
}

#[test]
fn dxn_flashes_last_their_animation_after_the_ramp() {
    let Some((_, _, mut scene)) = load("401dxn") else { return };
    scene.weather.as_mut().unwrap().restore(1, true);
    let camera = dxn_camera();
    scene.set_view(camera.position, camera.orientation());
    let f = flashes(&mut scene, 120.0);
    // The ramp (6 s) makes the lightning Gob anew each frame: a flash in it lasts a frame.
    assert!(longest(&f[..170]) <= 1, "a flash outlived its frame in the ramp");
    // After it a flash plays its animation through (flash01..03: 1.67 to 2 s).
    let l = longest(&f[200..]);
    assert!((45..=61).contains(&l), "the longest flash after the ramp: {l} frames");
    // Rolls 5 to 10 s apart, half of them thunder only: a flash every 15 s or so.
    let starts = f.windows(2).skip(200).filter(|w| !w[0] && w[1]).count();
    assert!((2..=20).contains(&starts), "{starts} flashes in 113 s");
}

#[test]
fn mal_lightning_without_rain_never_lasts() {
    let Some((_, _, mut scene)) = load("901mal") else { return };
    let w = scene.weather.as_mut().unwrap();
    assert_eq!((w.settings.chance_rain, w.settings.chance_lightning), (0, 100));
    w.restore(1, true);
    scene.set_view(Vec3::new(24.8, -10.8, 81.7), Quat::IDENTITY);
    let f = flashes(&mut scene, 120.0);
    // No rain Gobs: every frame's top check calls the setter, which makes the lightning Gob
    // anew; a flash is gone the frame after it starts.
    assert_eq!(scene.weather.as_ref().unwrap().made, None);
    assert!(longest(&f) <= 1);
    // The thunder still sounds.
    assert!(!scene.weather.as_ref().unwrap().thunder.is_empty());
}
