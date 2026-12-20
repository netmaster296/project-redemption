//! Which controllers of a module's room and object models (and their supermodels) carry Bezier
//! keys (column byte & 0xf0 == 0x10), counted by controller kind, in the model's nodes and in
//! its animations: `cargo run --release -p tsl-render --example bezierscan -- 151har 901mal ...`
use std::collections::{BTreeMap, BTreeSet};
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
        let mut seen = BTreeSet::new();
        let names: Vec<String> = area.rooms.iter().chain(&area.objects).flat_map(|p| [Some(p.model.clone()), p.head.clone()]).flatten().collect();
        for name in names {
            for model in res.model_chain(&name) {
                if !seen.insert(model.name.to_ascii_lowercase()) {
                    continue;
                }
                let mut kinds: BTreeMap<(String, u32, u8), usize> = BTreeMap::new();
                for n in &model.nodes {
                    for c in n.controllers.iter().filter(|c| c.is_bezier()) {
                        *kinds.entry(("node".into(), c.kind, c.columns)).or_default() += 1;
                    }
                }
                // BEZ_DUMP=MODEL prints that model's Bezier animation keys.
                let dump = std::env::var("BEZ_DUMP").is_ok_and(|m| m.eq_ignore_ascii_case(&model.name));
                for a in &model.animations {
                    for n in &a.nodes {
                        for c in n.controllers.iter().filter(|c| c.is_bezier() && c.keys() > 1) {
                            if dump {
                                println!("  {} {} kind {} times {:?}", a.name, n.name, c.kind, c.times);
                                for k in 0..c.keys().min(6) {
                                    println!("    {:?}", c.key(k));
                                }
                            }
                            *kinds.entry((a.name.clone(), c.kind, c.columns)).or_default() += 1;
                        }
                    }
                }
                if !kinds.is_empty() {
                    let list: Vec<String> = kinds.iter().map(|((a, k, col), n)| format!("{a}:{k}/0x{col:x} x{n}")).collect();
                    println!("{module} {}: {}", model.name, list.join(" "));
                }
            }
        }
    }
}
