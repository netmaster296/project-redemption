//! Prints the "talk" animation of each model named
//! on the command line, with the supermodel chain it is found in:
//! `cargo run --release -p tsl-render --example talkprobe -- p_attonh`.
use std::path::PathBuf;
use tsl_render::resources::{Resources, DEFAULT_TEXTURE_PACK};
fn main() {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }));
    let mut res = Resources::new(&game, Some("201tel"), DEFAULT_TEXTURE_PACK).unwrap();
    for head in std::env::args().skip(1) {
        let chain = res.model_chain(&head);
        println!("{head}: chain {:?}", chain.iter().map(|m| m.name.clone()).collect::<Vec<_>>());
        for m in &chain {
            let names: Vec<&str> = m.animations.iter().map(|a| a.name.as_str()).collect();
            println!("  {} animations: {}", m.name, names.len());
            if let Some(a) = m.animations.iter().find(|a| a.name.eq_ignore_ascii_case("talk")) {
                println!("  TALK in {}: length {}, transition {}, root {}, nodes {}", m.name, a.length, a.transition, a.root, a.nodes.len());
                for n in &a.nodes {
                    println!("    node {} controllers {:?}", n.name, n.controllers.iter().map(|c| (c.kind, c.times.len(), c.columns)).collect::<Vec<_>>());
                }
                if let Some(n) = a.nodes.iter().find(|n| n.name == "f_jaw_g") {
                    for c in &n.controllers { println!("    jaw ctl {} times {:?}", c.kind, c.times); }
                }
                println!("    events {:?}", a.events);
            }
            let vis: Vec<&str> = names.iter().copied().filter(|n| n.to_ascii_lowercase().contains("tlk") || n.to_ascii_lowercase().contains("talk") || n.to_ascii_lowercase().contains("lip")).collect();
            println!("  talk-ish: {vis:?}");
        }
    }
}
