//! The renderer's scene building over the real install (TSL_DIR, or the Steam install;
//! skipped without one): areas load with their rooms, lightmaps, objects and lights, skinned
//! creatures stay on their feet through their idle animation, and a headless render of a
//! module comes out lit.

use std::path::PathBuf;

use glam::Vec3;
use tsl_render::area::{Area, ObjectKind};
use tsl_render::camera::Camera;
use tsl_render::gpu::{FogMode, Gpu, Options};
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
    let area = Area::load(&mut res, module, true).unwrap();
    let scene = Scene::build(&mut res, &area, 0.0);
    Some((res, area, scene))
}

#[test]
fn areas_build() {
    for module in ["001ebo", "101per", "203tel", "601dan", "701kor"] {
        let Some((res, area, scene)) = load(module) else { return };
        let rooms = scene.instances.iter().filter(|i| i.placed.kind == ObjectKind::Room).count();
        assert_eq!(rooms, area.layout.rooms.len(), "{module}: every LYT room has its model");
        let lightmapped = scene.items.iter().filter(|i| i.material.lightmap.is_some()).count();
        assert!(lightmapped > 50, "{module}: {lightmapped} lightmapped meshes");
        assert!(scene.items.iter().any(|i| i.material.diffuse_texture.is_some()));
        assert!(!scene.lights.is_empty(), "{module}: no lights");
        let textures_missing = res.missing.iter().filter(|m| m.ends_with("(texture)")).count();
        eprintln!(
            "{module}: {} instances, {} meshes ({lightmapped} lightmapped), {} lights, {textures_missing} textures missing",
            scene.instances.len(),
            scene.items.len(),
            scene.lights.len()
        );
    }
}

#[test]
fn creatures_stand_through_their_idle() {
    let Some((_, _, mut scene)) = load("203tel") else { return };
    let creatures: Vec<usize> = (0..scene.instances.len())
        .filter(|&i| scene.instances[i].placed.kind == ObjectKind::Creature && scene.instances[i].attach.is_none())
        .collect();
    assert!(creatures.len() >= 10);
    assert!(creatures.iter().all(|&i| !scene.instances[i].animations.is_empty()), "every 203tel creature has an idle");
    for time in [0.0, 0.7, 2.3] {
        scene.update(time);
        for &c in &creatures {
            let ground = scene.instances[c].placed.position[2];
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for item in scene.items.iter().filter(|it| it.instance == c) {
                let (positions, normals) =
                    scene.skinned(item).unwrap_or_else(|| (item.geometry.positions.clone(), item.geometry.normals.clone()));
                let to_world = scene.item_transform(item);
                for p in &positions {
                    let z = to_world.transform_point3(Vec3::from(*p)).z;
                    lo = lo.min(z);
                    hi = hi.max(z);
                }
                assert!(normals.iter().flatten().all(|v| v.is_finite()));
            }
            let name = &scene.instances[c].placed.template;
            assert!((lo - ground).abs() < 0.3, "{name} at t={time}: feet at {lo}, ground {ground}");
            assert!(hi - ground > 0.5 && hi - ground < 2.5, "{name} at t={time}: top at {hi}, ground {ground}");
        }
    }
}

#[test]
fn renders_headless() {
    let Some((_, _, scene)) = load("203tel") else { return };
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    let Ok(mut gpu) = pollster::block_on(Gpu::new(&instance, None, 1)) else {
        eprintln!("no GPU: skipped");
        return;
    };
    gpu.load_scene(&scene);
    let camera = Camera::new(Vec3::new(44.274, -38.715, 1.863), 33.75, -12.0);
    let options = Options { width: 320, height: 180, samples: 1, fog: FogMode::Game, gamma: 1.0, clear: [0.0; 3], glow: false, soft_shadows: false };
    let path = std::env::temp_dir().join("tsl-render-test-203tel.png");
    gpu.screenshot(&scene, &camera, &options, &path).unwrap();
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut pixels).unwrap();
    let mean: f64 = pixels.as_chunks::<4>().0.iter().map(|p| (p[0] as f64 + p[1] as f64 + p[2] as f64) / 3.0).sum::<f64>() / (320.0 * 180.0);
    // The room is lit (mean around 50 of 255), not black and not blown out.
    assert!(mean > 20.0 && mean < 160.0, "mean brightness {mean}");
    let _ = std::fs::remove_file(path);
}

#[test]
fn particles_run_in_rooms() {
    let Some((_, _, scene)) = load("701kor") else { return };
    let alive: usize = scene.emitters.iter().map(|e| e.emitter.particles.len()).sum();
    // The warm-up leaves Korriban's sand and dust under way.
    assert!(scene.emitters.len() >= 20 && alive > 500, "{} emitters, {alive} particles", scene.emitters.len());
    for e in &scene.emitters {
        for p in &e.emitter.particles {
            assert!(p.pos.is_finite() && p.vel.is_finite(), "{:?}", p);
            assert!(p.age <= e.emitter.values.get(tsl_render::particles::key::LIFE_EXP) + 1e-3);
        }
    }
    let mut vertices = Vec::new();
    let batches = scene.particle_batches(Vec3::new(70.0, 100.0, 20.0), Vec3::Y, &mut vertices);
    assert_eq!(vertices.len(), 4 * alive, "four vertices a particle (no Motion_Blur or Linked emitters here)");
    assert_eq!(batches.iter().map(|b| b.count as usize).sum::<usize>(), vertices.len());
    assert!(vertices.iter().all(|v| v.position.iter().all(|c| c.is_finite())));
}

#[test]
fn wielded_items_hang_on_the_hands() {
    let Some(root) = install() else { return };
    let mut res = Resources::new(&root, Some("203tel"), DEFAULT_TEXTURE_PACK).unwrap();
    let mut area = Area::load(&mut res, "203tel", false).unwrap();
    // A creature with a lightsaber (baseitems row 8, w_lghtsbr) of variation 3 in the right hand.
    let appearance = res.table("appearance").and_then(|t| (0..t.rows()).find(|&r| t.get(r, "label") == Some("P_MAL_A_MED_01"))).unwrap();
    let mut c = tsl_world::Creature::new(tsl_world::INVALID);
    c.stats.appearance_type = appearance as u16;
    let mut saber = tsl_world::Item::new(tsl_world::INVALID);
    let row = res.table("baseitems").and_then(|t| (0..t.rows()).find(|&r| t.get(r, "itemclass").is_some_and(|c| c.eq_ignore_ascii_case("w_lghtsbr")))).unwrap();
    saber.base_item = row as u32;
    saber.model_variation = 3;
    c.equipment.push((0x10, saber));
    area.add_creature(&mut res, &c);
    let weapons = &area.objects.last().unwrap().weapons;
    assert_eq!(weapons.len(), 1);
    assert_eq!((weapons[0].hook.as_str(), weapons[0].model.as_str()), ("rhand", "w_lghtsbr_003"));
    let mut scene = Scene::build(&mut res, &area, 0.0);
    let item = scene.instances.iter().position(|i| i.placed.kind == ObjectKind::Item).expect("the saber's instance");
    let (body, hand) = scene.instances[item].attach.expect("attached");
    assert!(scene.instances[body].model.nodes[hand].name.eq_ignore_ascii_case("rhand"));
    // Its blade meshes, scaled to nothing out of combat and to full length powered.
    let blade_length = |scene: &Scene| -> f32 {
        let mut hi = 0.0f32;
        for it in scene.items.iter().filter(|it| it.instance == item && it.material.two_sided) {
            let t = scene.item_transform(it);
            let base = t.transform_point3(Vec3::ZERO);
            for p in &it.geometry.positions {
                hi = hi.max((t.transform_point3(Vec3::from(*p)) - base).length());
            }
        }
        hi
    };
    assert!(scene.items.iter().filter(|it| it.instance == item && it.material.two_sided).count() == 2, "two blade planes");
    assert!(blade_length(&scene) < 1e-3);
    scene.set_weapons_powered(true);
    let length = blade_length(&scene);
    assert!(length > 0.8 && length < 1.5, "blade {length} m");
}

/// KOTOR I's areas draw through the same code (TSL_K1_DIR, or the Steam install; skipped
/// without one): its models are read in their own layout, its modules are RIM pairs.
#[test]
fn kotor1_area_builds() {
    let dir = std::env::var_os("TSL_K1_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\common\swkotor"));
    if !dir.join("chitin.key").is_file() {
        eprintln!("no KOTOR I install (set TSL_K1_DIR): skipped");
        return;
    }
    let mut res = Resources::new(&dir, Some("danm13"), DEFAULT_TEXTURE_PACK).unwrap();
    let area = Area::load(&mut res, "danm13", true).unwrap();
    assert_eq!(area.name, "m13aa");
    let scene = Scene::build(&mut res, &area, 0.0);
    let rooms = scene.instances.iter().filter(|i| i.placed.kind == ObjectKind::Room).count();
    assert_eq!(rooms, area.layout.rooms.len());
    assert!(scene.instances.iter().all(|i| i.model.game == tsl_formats::mdl::Game::Kotor1 || i.placed.kind != ObjectKind::Room));
    assert!(scene.items.iter().filter(|i| i.material.lightmap.is_some()).count() > 100);
    assert!(scene.items.iter().any(|i| i.skin.is_some()));
}

/// the game's skinning (src/skin.rs) puts the 203TEL creatures' vertices where the matrix blend it
/// replaced did, to a few millimetres (the blend renormalises weights and keeps scale; the game's
/// does neither), at rest and in motion, and every skin has its exe rows.
#[test]
fn game_skinning_agrees_with_the_matrix_blend() {
    let Some((_, _, mut scene)) = load("203tel") else { return };
    let (mut compared, mut worst, mut missing) = (0usize, 0.0f32, 0usize);
    for time in [0.0, 0.7, 2.3] {
        scene.update(time);
        for item in scene.items.iter().filter(|it| it.skin.is_some()) {
            if item.skin.as_ref().unwrap().exe.is_none() {
                missing += 1;
                continue;
            }
            let (exe, _) = scene.skinned_with(item, true).unwrap();
            let (blend, _) = scene.skinned_with(item, false).unwrap();
            for (a, b) in exe.iter().zip(&blend) {
                worst = worst.max(Vec3::from(*a).distance(Vec3::from(*b)));
                compared += 1;
            }
        }
    }
    assert!(compared > 1000, "{compared} vertices");
    assert_eq!(missing, 0, "skins without exe rows");
    assert!(worst < 0.001, "worst vertex differs by {worst} m");
    eprintln!("exe skinning vs matrix blend: {compared} vertices, worst {worst} m");
}
