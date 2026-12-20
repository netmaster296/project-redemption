//! Which meshes cover a pixel of a camera's view, nearest first, with their material numbers:
//! `cargo run --release -p tsl-render --example pick -- 301nar GAME_CAMERA X Y [TIME [W H]]`
//! where GAME_CAMERA is a capture sidecar's `game_camera` ("x,y,z,w,qx,qy,qz") and X, Y a pixel
//! of the 1280x720 picture (the rendering is not needed: the triangles are projected on the CPU).
use std::path::PathBuf;

use glam::{Vec3, Vec4};
use tsl_render::area::Area;
use tsl_render::camera::Camera;
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};
use tsl_render::scene::Scene;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }));
    let module = &args[0];
    let v: Vec<f32> = args[1].split(',').map(|n| n.parse().unwrap()).collect();
    let (px, py): (f32, f32) = (args[2].parse().unwrap(), args[3].parse().unwrap());
    let time: f32 = args.get(4).map_or(3.0, |t| t.parse().unwrap());
    let (w, h): (f32, f32) = (args.get(5).map_or(1280.0, |t| t.parse().unwrap()), args.get(6).map_or(720.0, |t| t.parse().unwrap()));
    let camera = Camera::from_game(Vec3::new(v[0], v[1], v[2]), v[3], v[4], v[5], v[6]);
    let mut res = Resources::new(&game, Some(module), DEFAULT_TEXTURE_PACK).unwrap();
    let area = Area::load(&mut res, module, true).unwrap();
    let mut scene = Scene::build(&mut res, &area, time);
    scene.update(time);
    let vp = camera.projection(w / h) * camera.view();
    let ndc = (px / w * 2.0 - 1.0, 1.0 - py / h * 2.0);
    let mut hits: Vec<(f32, usize)> = Vec::new();
    for (i, item) in scene.items.iter().enumerate() {
        let world = scene.item_transform(item);
        let (positions, _) = scene.skinned(item).unwrap_or_else(|| (item.geometry.positions.clone(), item.geometry.normals.clone()));
        let clip: Vec<Vec4> = positions.iter().map(|p| vp * world.transform_point3(Vec3::from(*p)).extend(1.0)).collect();
        for tri in item.geometry.indices.chunks_exact(3) {
            let c = [clip[tri[0] as usize], clip[tri[1] as usize], clip[tri[2] as usize]];
            if c.iter().any(|c| c.w <= 0.01) {
                continue;
            }
            let p: Vec<(f32, f32)> = c.iter().map(|c| (c.x / c.w, c.y / c.w)).collect();
            let d = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
            if d.abs() < 1e-12 {
                continue;
            }
            let b1 = ((ndc.0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (ndc.1 - p[0].1)) / d;
            let b2 = ((p[1].0 - p[0].0) * (ndc.1 - p[0].1) - (ndc.0 - p[0].0) * (p[1].1 - p[0].1)) / d;
            let b0 = 1.0 - b1 - b2;
            if b0 >= 0.0 && b1 >= 0.0 && b2 >= 0.0 {
                hits.push((b0 * c[0].w + b1 * c[1].w + b2 * c[2].w, i));
            }
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    hits.dedup_by_key(|h| h.1);
    for (depth, i) in hits.iter().take(8) {
        let item = &scene.items[*i];
        let m = &item.material;
        let inst = &scene.instances[item.instance];
        println!(
            "{depth:7.2} item {i} {} / node {} ({}) kind {:?} tex {:?} lightmap {:?} blend {:?} diffuse {:?} ambient {:?} selfillum {:?} alpha {} tint {:?} fog {} object {} anims {:?}",
            inst.placed.model,
            item.name,
            item.node,
            inst.placed.kind,
            m.diffuse_texture.as_ref().map(|t| t.name.clone()),
            m.lightmap.as_ref().map(|t| t.name.clone()),
            m.blending,
            m.diffuse,
            m.ambient,
            m.self_illum,
            m.alpha,
            item.tweak,
            item.affected_by_fog,
            item.is_object,
            inst.animations,
        );
        if item.is_object && inst.chunk_of.is_none() {
            let (at, r) = scene.gob_place(item.instance);
            println!("        Gob at {at:?} radius {r}: illumination list {:?}", scene.gob_lights(at, r).iter().map(|(l, ratio)| (l.position, l.radius, *ratio)).collect::<Vec<_>>());
        }
        let world = scene.item_transform(item);
        let pts: Vec<Vec3> = item.geometry.positions.iter().map(|p| world.transform_point3(Vec3::from(*p))).collect();
        let (lo, hi) = pts.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(l, h), p| (l.min(*p), h.max(*p)));
        let (centre, radius) = ((lo + hi) * 0.5, (hi - lo).length() * 0.5);
        for (light, colour) in scene.lights_for(item, centre, radius) {
            println!("        light at {:?} radius {} colour {:?} ambient_only {} dyn {} affect {} owner {}", light.position, light.radius, colour, light.ambient_only, light.dynamic_type, light.affect_dynamic, scene.instances.get(light.owner).map_or("(none)", |i| i.placed.model.as_str()));
        }
    }
}
