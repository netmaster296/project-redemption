//! Room Gob spheres, to set against the live sidecars' "room" records:
//! `cargo run --release -p tsl-render --example roomsphere -- MODULE [ROOM...]`
//! prints, per layout room (its index is the record's `owner`), the "<model>a" node, the sphere of
//! that subtree alone, of the whole model, and at the model's animloop1
//! start, each times 1.35.
use std::path::PathBuf;

use tsl_render::anim::Pose;
use tsl_render::area::Area;
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};
use tsl_render::room_gob::{gob_node, gob_sphere};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }));
    let module = &args[0];
    let mut res = Resources::new(&game, Some(module), DEFAULT_TEXTURE_PACK).unwrap();
    let area = Area::load(&mut res, module, true).unwrap();
    for (i, room) in area.layout.rooms.iter().enumerate() {
        let name = room.model.as_str().to_string();
        if args.len() > 1 && !args[1..].iter().any(|a| a.eq_ignore_ascii_case(&name)) {
            continue;
        }
        let Some(model) = res.model(&name) else { continue };
        let rest = Pose::rest(&model);
        let node = gob_node(&model);
        let ci = model.nodes.iter().position(|n| n.name.eq_ignore_ascii_case(&format!("{name}a")));
        let sub = node.map(|a| gob_sphere(&model, &rest.local, Some(a), 1.0).1);
        let whole = gob_sphere(&model, &rest.local, None, 1.0).1;
        let chain = res.model_chain(&name);
        let looped = tsl_render::anim::find_animation(&chain, "animloop1").map(|a| {
            let mut pose = Pose::rest(&model);
            pose.animate_at(&rest, &model, a, 0.0, 1.0);
            gob_sphere(&model, &pose.local, None, 1.0).1
        });
        let anim_rest = rest.world(&model);
        let tree = tsl_render::room_gob::GobInfo::new(&model, &rest.local, true);
        let base = glam::Mat4::from_translation(glam::Vec3::from(room.position));
        let rb = tsl_render::gob_lights::room_box(&model, &anim_rest, base, &|n| !tree.is_gob_part(n));
        let statics = model.nodes.iter().enumerate().filter(|(n, x)| x.mesh().is_some() && !tree.is_gob_part(*n)).count();
        let bg = model.nodes.iter().enumerate().filter(|(n, x)| x.mesh().is_some_and(|m| m.background_geometry) && !tree.is_gob_part(*n)).count();
        println!("#{i} {name}: lyt {:?} static meshes {statics} (background {bg}), box {:?}", room.position, rb);
        println!(
            "#{i} {name}: 'a' node {:?} (case-insensitive {:?}), subtree {:?}, whole model {whole:.3}, at animloop1 0 s {:?}, bbox {:?}",
            node.map(|a| model.nodes[a].name.clone()),
            ci.map(|a| model.nodes[a].name.clone()),
            sub,
            looped,
            model.bounding_box
        );
    }
}
