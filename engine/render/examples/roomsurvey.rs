//! For each module named: its rooms with animloops, whether the model has the "<model>a" node (a Gob
//! in the game) and which animloops key selfillumcolor (100), alpha (132) or light controllers:
//! `cargo run --release -p tsl-render --example roomsurvey -- 151har 301nar ...`
use std::path::PathBuf;

use tsl_render::area::Area;
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};

fn main() {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }));
    for module in std::env::args().skip(1) {
        let mut res = Resources::new(&game, Some(&module), DEFAULT_TEXTURE_PACK).unwrap();
        let Ok(area) = Area::load(&mut res, &module, true) else {
            println!("{module}: no area");
            continue;
        };
        for room in &area.rooms {
            let Some(model) = res.model(&room.model) else { continue };
            let chain = res.model_chain(&room.model);
            let gob = model.nodes.iter().any(|n| n.name.eq_ignore_ascii_case(&format!("{}a", room.model)));
            let mut loops = Vec::new();
            for name in ["animloop1", "animloop2", "animloop3"] {
                if let Some(a) = tsl_render::anim::find_animation(&chain, name) {
                    let mut kinds = std::collections::BTreeMap::<u32, usize>::new();
                    for n in &a.nodes {
                        for c in &n.controllers {
                            if matches!(c.kind, 100 | 132 | 76 | 88 | 140) {
                                *kinds.entry(c.kind).or_default() += 1;
                            }
                        }
                    }
                    loops.push(format!("{name}(len {} tr {} nodes {} keyed {:?})", a.length, a.transition, a.nodes.len(), kinds));
                }
            }
            if !loops.is_empty() || gob {
                println!("{module} {} gob_node {gob} {}", room.model, loops.join(" "));
            }
        }
    }
}
