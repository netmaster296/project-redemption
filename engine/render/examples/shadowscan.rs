//! Which shipped content reaches the projection code: per module
//! the meshes flagged to cast (shadow byte) or to beam (beaming byte) by the kind of the instance
//! they sit on, the skins among them, and the lights with a radius of 1000 or more (the sun
//! case of and ):
//! `cargo run --release -p tsl-render --example shadowscan -- 101per 151har...`
use std::collections::BTreeMap;
use std::path::PathBuf;

use tsl_formats::mdl::{MeshKind, Part};
use tsl_render::area::{Area, ObjectKind};
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};
use tsl_render::scene::Scene;

fn main() {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }));
    let mut totals = BTreeMap::<String, usize>::new();
    for module in std::env::args().skip(1) {
        let mut res = Resources::new(&game, Some(&module), DEFAULT_TEXTURE_PACK).unwrap();
        let Ok(area) = Area::load(&mut res, &module, true) else {
            println!("{module}: no area");
            continue;
        };
        let scene = Scene::build(&mut res, &area, 0.0);
        let mut seen = std::collections::BTreeSet::new();
        let mut per = BTreeMap::<String, usize>::new();
        for inst in &scene.instances {
            let kind = match inst.placed.kind {
                ObjectKind::Room => "room",
                ObjectKind::Placeable => "placeable",
                ObjectKind::Door => "door",
                ObjectKind::Creature => "creature",
                ObjectKind::Item => "item",
            };
            for (i, node) in inst.model.nodes.iter().enumerate() {
                if let Part::Mesh(m) = &node.part {
                    let shape = match m.kind {
                        MeshKind::Skin(_) => "skin",
                        MeshKind::Lightsaber(_) => "saber",
                        _ => "mesh",
                    };
                    for (flag, on) in [("shadow", m.shadow), ("beaming", m.beaming)] {
                        if on && seen.insert((inst.placed.template.clone(), i, flag)) {
                            *per.entry(format!("{kind} {shape} {flag}")).or_default() += 1;
                            *totals.entry(format!("{kind} {shape} {flag}")).or_default() += 1;
                        }
                    }
                }
            }
        }
        let suns = scene.lights.iter().filter(|l| l.radius >= 1000.0).count();
        let sun_shadow = scene.lights.iter().filter(|l| l.radius >= 1000.0 && l.shadow).count();
        println!("{module}: {per:?}; lights radius >= 1000: {suns} (shadow word {sun_shadow})");
    }
    println!("TOTAL {totals:?}");
}
