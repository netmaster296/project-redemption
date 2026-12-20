use std::collections::BTreeMap;
use std::path::PathBuf;

use tsl_render::area::Area;
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};
use tsl_render::scene::Scene;

fn main() {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }));
    for module in std::env::args().skip(1) {
        let mut res = Resources::new(&game, Some(&module), DEFAULT_TEXTURE_PACK).unwrap();
        let Ok(area) = Area::load(&mut res, &module, true) else {
            println!("{module}: no area");
            continue;
        };
        let scene = Scene::build(&mut res, &area, 0.0);
        let mut kinds = BTreeMap::<(u32, bool), usize>::new();
        for l in &scene.lights {
            *kinds.entry((l.dyn_type, l.affect_dynamic)).or_default() += 1;
        }
        println!("{module}: {} lights; (dynamic type, affect dynamic): {kinds:?}", scene.lights.len());
        for l in scene.lights.iter().filter(|l| l.affect_dynamic != (l.dyn_type == 1)) {
            println!(
                "  differs: at {:.2},{:.2},{:.2} r {} type {} affect {} colour {:.3},{:.3},{:.3}",
                l.position.x, l.position.y, l.position.z, l.radius, l.dyn_type, l.affect_dynamic, l.plain.x, l.plain.y, l.plain.z
            );
        }
    }
}
