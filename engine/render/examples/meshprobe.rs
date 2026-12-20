//! A model's mesh nodes as the MDL has them (material fields, flags, texture, TXI):
//! `cargo run --release -p tsl-render --example meshprobe -- MODULE MODEL [NODE_SUBSTRING]`
use std::path::PathBuf;

use tsl_formats::mdl::Part;
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }));
    let mut res = Resources::new(&game, Some(&args[0]), DEFAULT_TEXTURE_PACK).unwrap();
    let filter = args.get(2).map(|s| s.to_ascii_lowercase());
    let Some(model) = res.model(&args[1]) else {
        println!("{}: not found", args[1]);
        return;
    };
    // TSL_TREE=1: every node with its parent chain, and the lights' flags and controllers.
    if std::env::var_os("TSL_TREE").is_some() {
        for (i, n) in model.nodes.iter().enumerate() {
            let mut chain = Vec::new();
            let mut at = n.parent;
            while let Some(p) = at {
                chain.push(model.nodes[p].name.as_str());
                at = model.nodes[p].parent;
            }
            let kind = match &n.part {
                Part::Mesh(_) => "mesh".to_string(),
                Part::Light(l) => format!(
                    "light priority {} ambient_only {} dynamic_type {} affect_dynamic {} shadow {} fading {}",
                    l.priority, l.ambient_only, l.dynamic_type, l.affect_dynamic, l.shadow, l.fading
                ),
                _ => "other".to_string(),
            };
            println!("{i} {} <- {} : {kind} at {:?}", n.name, chain.join(" <- "), n.position);
            if matches!(n.part, Part::Light(_)) {
                for c in &n.controllers {
                    let vals: Vec<Vec<f32>> = (0..c.keys().min(3)).map(|k| c.key(k).to_vec()).collect();
                    println!("    controller {} keys {} first {:?}", c.kind, c.keys(), vals);
                }
            }
        }
        return;
    }
    let mut textures = Vec::new();
    for (i, n) in model.nodes.iter().enumerate() {
        if filter.as_ref().is_some_and(|f| !n.name.to_ascii_lowercase().contains(f.as_str())) {
            continue;
        }
        let Part::Mesh(m) = &n.part else { continue };
        println!(
            "node {i} {} kind {:?} tex {:?} diffuse {:?} ambient {:?} hint {} render {} shadow {} beaming {} background {} lightmapped {} animate_uv {} uv_dir {:?} jitter {} {} faces {}",
            n.name,
            std::mem::discriminant(&m.kind),
            m.textures,
            m.diffuse,
            m.ambient,
            m.transparency_hint,
            m.render,
            m.shadow,
            m.beaming,
            m.background_geometry,
            m.lightmapped,
            m.animate_uv,
            m.uv_direction,
            m.uv_jitter,
            m.uv_jitter_speed,
            m.index_lists.iter().map(|l| l.len() / 3).sum::<usize>(),
        );
        for c in &n.controllers {
            let vals: Vec<Vec<f32>> = (0..c.keys().min(6)).map(|k| c.key(k).to_vec()).collect();
            println!("    controller {} cols {} keys {} first {:?}", c.kind, c.columns, c.keys(), vals);
        }
        let t = &m.textures[0];
        if !t.is_empty() && !t.eq_ignore_ascii_case("null") && !textures.contains(t) {
            textures.push(t.clone());
        }
    }
    for t in textures {
        match res.texture(&t) {
            Some(tex) => {
                // TSL_DUMP=DIR writes each texture's top level as DIR/<name>.rgba (raw RGBA8).
                if let Some(dir) = std::env::var_os("TSL_DUMP")
                    && let Ok(rgba) = tex.texture.rgba(0, 0)
                {
                    let _ = std::fs::write(PathBuf::from(dir).join(format!("{t}.rgba")), rgba);
                }
                println!("texture {t}: {}x{} {:?} alpha_mean {} has_alpha {} txi {:?} / {:?}", tex.texture.width, tex.texture.height, tex.texture.format, tex.alpha_mean, tex.has_alpha, tex.texture.txi, tex.txi)
            }
            None => println!("texture {t}: missing"),
        }
    }
}
