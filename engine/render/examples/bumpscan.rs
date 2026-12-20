//! Which shipped content reaches PartTriMesh::Draw's rarer paths ( section 5, "What the AMD chain
//! asks for"), per module and in total, each model's mesh counted once:
//!
//! - path 6 (RenderBumpmapFallback): a bump map with the tangent bases and neither lightmap nor environment map
//! - path 8 (RenderEMLM): a lightmap and an environment map, and how many of those have a cube environment map
//! (mode 0x16 picks its program by the lightmap's cube flag, so a cube map there gets the 2D program)
//! - creature meshes with a lightmap (Force sight's highlight modes 0x33 and 0x35 have no ARB handler; only a
//! highlighted Gob, a creature, asks for them) and creature meshes with an environment map (mode 0x34)
//! - creatures whose Hologram is set, and meshes marked `hologram_donotdraw`
//! - skin meshes (RenderSkinnedVP) and those with a cube or a 2D environment map (GetSkinCubeMapVP's ARB text, or
//! GetSkinSphereMapVP's `!!VP1.0` one).
//!
//! `cargo run --release -p tsl-render --example bumpscan -- [MODULE...]` (no module: every module of the install).
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use tsl_formats::mdl::Part;
use tsl_render::area::{Area, ObjectKind};
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};
use tsl_render::scene::{Blend, Scene};

fn main() {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }));
    let mut modules: Vec<String> = std::env::args().skip(1).collect();
    if modules.is_empty() {
        let mut names = BTreeSet::new();
        for entry in std::fs::read_dir(game.join("modules")).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if let Some(stem) = name.strip_suffix(".rim").or_else(|| name.strip_suffix(".mod"))
                && !stem.ends_with("_s")
                && !stem.ends_with("_dlg")
            {
                names.insert(stem.to_string());
            }
        }
        modules = names.into_iter().collect();
    }
    println!("path 0xf: never");
    let mut totals = BTreeMap::<&str, usize>::new();
    let mut seen = BTreeSet::new();
    let mut holograms = Vec::new();
    for module in &modules {
        let Ok(mut res) = Resources::new(&game, Some(module), DEFAULT_TEXTURE_PACK) else {
            println!("{module}: no resources");
            continue;
        };
        let Ok(area) = Area::load(&mut res, module, true) else {
            println!("{module}: no area");
            continue;
        };
        if let Some(sim) = &area.sim {
            for o in &area.objects {
                if o.kind == ObjectKind::Creature
                    && let Some(c) = o.object.and_then(|id| sim.creature(id))
                    && c.data.hologram != 0
                {
                    holograms.push(format!("{module} {} ({})", o.template, o.model));
                }
            }
        }
        let scene = Scene::build(&mut res, &area, 0.0);
        let mut per = BTreeMap::<&str, usize>::new();
        for item in &scene.items {
            let inst = &scene.instances[item.instance];
            if !seen.insert((inst.model.name.clone(), item.node)) {
                continue;
            }
            let Some(node) = inst.model.nodes.get(item.node) else { continue };
            let Part::Mesh(mesh) = &node.part else { continue };
            let m = &item.material;
            let creature = inst.placed.kind == ObjectKind::Creature;
            let mut count = |what: &'static str| {
                *per.entry(what).or_default() += 1;
                *totals.entry(what).or_default() += 1;
            };
            count("meshes");
            if m.blending == Blend::Opaque {
                count("path 6 (bump map, tangent bases)");
            }
            if m.lightmap.is_some() && m.envmap.is_some() {
                count("path 8 (lightmap and environment map)");
                if m.envmap.as_ref().is_some_and(|t| t.texture.cube) {
                    count("path 8 with a cube environment map");
                }
            }
            if creature && m.lightmap.is_some() {
                count("creature mesh with a lightmap");
            }
            if creature && m.envmap.is_some() {
                count("creature mesh with an environment map");
            }
            if mesh.hide_in_holograms {
                count("hologram_donotdraw");
            }
            // RenderSkinnedVP's leaves (skin_vp.rs): a 2D environment map takes GetSkinSphereMapVP's !!VP1.0 text.
            if item.skin.is_some() {
                count("skin mesh");
                match m.envmap.as_ref().map(|t| t.texture.cube) {
                    Some(true) => count("skin with a cube environment map"),
                    Some(false) => count("skin with a 2D environment map (the sphere-map program)"),
                    None => {}
                }
            }
        }
        println!("{module}: {per:?}");
    }
    println!("TOTAL {totals:?}");
    println!("creatures with Hologram set: {}", holograms.len());
    for h in &holograms {
        println!("    {h}");
    }
}
