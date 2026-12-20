//! A model's mesh materials as the draw takes them, from the install:
//! `cargo run --release -p tsl-render --example matprobe -- MODULE MODEL [MODEL...]`
//! prints each mesh node's diffuse, ambient, static self-illumination (controller
//! 100) and alpha (132), its textures, and the texture's TXI environment map and alpha mean.
use std::path::PathBuf;

use tsl_formats::mdl::Part;
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }));
    let mut res = Resources::new(&game, Some(&args[0]), DEFAULT_TEXTURE_PACK).unwrap();
    for name in &args[1..] {
        let Some(model) = res.model(name) else {
            println!("{name}: not found");
            continue;
        };
        println!("{name}: {} nodes", model.nodes.len());
        for n in &model.nodes {
            let Part::Mesh(mesh) = &n.part else { continue };
            let si = tsl_render::anim::static_value(n, 100, 3);
            let al = tsl_render::anim::static_value(n, 132, 1);
            println!(
                "  {}: diffuse {:?} ambient {:?} selfillum {:?} alpha {:?} textures {:?} render {} kind {:?}",
                n.name,
                mesh.diffuse,
                mesh.ambient,
                si,
                al,
                &mesh.textures[..mesh.texture_count as usize],
                mesh.render,
                std::mem::discriminant(&mesh.kind)
            );
        }
    }
}
