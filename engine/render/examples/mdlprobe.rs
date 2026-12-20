//! A room or object model's animated material controllers, from the install:
//! `cargo run --release -p tsl-render --example mdlprobe -- MODULE MODEL [MODEL...]`
//! prints whether the model has the "<model>a" node (SpawnPartsForTile's Gob test), every
//! animation's length and transition, and for each animation node its selfillumcolor (100),
//! alpha (132), light colour (76), radius (88) and multiplier (140) keys.
use std::path::PathBuf;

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
        let gob_node = format!("{name}a");
        println!("{name}: {} nodes, 'a' node {}", model.nodes.len(), model.nodes.iter().any(|n| n.name.eq_ignore_ascii_case(&gob_node)));
        for (i, n) in model.nodes.iter().enumerate() {
            let si = tsl_render::anim::static_value(n, 100, 3);
            let al = tsl_render::anim::static_value(n, 132, 1);
            if si.is_some() || al.is_some() {
                println!("  node {i} {} selfillum {:?} alpha {:?}", n.name, si, al);
            }
        }
        for a in &model.animations {
            println!("  animation {} length {} transition {} nodes {}", a.name, a.length, a.transition, a.nodes.len());
            for n in &a.nodes {
                for c in &n.controllers {
                    if matches!(c.kind, 100 | 132 | 76 | 88 | 140) {
                        let vals: Vec<Vec<f32>> = (0..c.keys()).map(|k| c.key(k).to_vec()).collect();
                        println!("    {} ctl {} cols {} times {:?} values {:?}", n.name, c.kind, c.columns, c.times, vals);
                    }
                }
            }
        }
    }
}
