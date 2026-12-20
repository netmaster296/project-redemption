use std::path::PathBuf;

use tsl_formats::mdl::{Model, RoundTrip, compare_round_trip, write_ascii};
use tsl_formats::{Install, ResType};

const DEFAULT_INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

/// The categories the text carries whole.
const EXACT: [&str; 16] = [
    "model header (name, classes, fog, supermodel, scale, head)",
    "model bounds and radius",
    "model nodes: type",
    "animations: count",
    "animation nodes: tree",
    "animation nodes: type",
    "meshes: settings (textures, colours, flags)",
    "meshes: texture coordinates",
    "faces: materials",
    "lights",
    "emitters",
    "references",
    "walkmesh AABB trees",
    "dangly: displacement, tightness, period",
    "skins: tbone_ref_inv, boneconstantindices",
    "lightsabers: positions and texture coordinates",
];

#[test]
fn install_models_survive_the_text() {
    let dir = std::env::var_os("TSL_DIR").map_or_else(|| PathBuf::from(DEFAULT_INSTALL), PathBuf::from);
    if !dir.join("chitin.key").is_file() {
        eprintln!("no KOTOR II install at {} (set TSL_DIR): skipped", dir.display());
        return;
    }
    let install = Install::open(&dir).expect("install opens");
    let (mdl, mdx) = (ResType::from_extension("mdl").unwrap(), ResType::from_extension("mdx").unwrap());
    let mut names: Vec<String> =
        install.bifs.iter().flat_map(|b| b.entries.iter().filter(|e| e.restype == mdl).map(|e| e.resref.as_str().to_ascii_lowercase())).collect();
    names.sort();
    names.dedup();
    let mut total = RoundTrip::default();
    let mut models = 0;
    for name in names.iter().step_by(4) {
        let Some(bytes) = install.bif_resource(name, mdl).unwrap() else { continue };
        let rows = install.bif_resource(name, mdx).unwrap().unwrap_or_default();
        let Ok(model) = Model::parse(&bytes, &rows) else { continue };
        let back = Model::parse_ascii(write_ascii(&model).as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"));
        total.merge(&compare_round_trip(&model, &back), name);
        models += 1;
    }
    assert!(models > 500, "only {models} models");
    for category in EXACT {
        let Some(t) = total.categories.get(category) else { continue };
        assert_eq!(t.different, 0, "{category}: {} of {} different, e.g. {:?}", t.different, t.compared, t.example);
    }
    let positions = &total.categories["meshes: vertex positions in order"];
    assert!(positions.different * 1000 < positions.compared, "vertex order: {} of {}", positions.different, positions.compared);
}
