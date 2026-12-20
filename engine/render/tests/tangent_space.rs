//! The tangent space CalculateTangentSpaceBasis computes (src/bump.rs) against the one the shipped
//! bump-mapped models carry in their MDX rows. the engine reads the rows as they are (it computes the
//! basis only for meshes the ASCII parser built and for bump-mapped skin parts), so the rows are the
//! toolset's answer: the standalone flow is held to them as a sanity check on shipped data, not bit for bit
//! (the toolset's arithmetic and its smoothing groups, which the binary format does not keep, are
//! not the game's; every face is taken to share one group). Skipped without a KOTOR II install.

use std::collections::HashMap;
use std::path::PathBuf;

use tsl_formats::mdl::Model;
use tsl_formats::{Archive, Install, ResType};
use tsl_render::bump::{TangentFace, TangentVertex, tangent_space_basis};

thread_local! { static TRIPLES: std::cell::RefCell<[[[u32; 2]; 3]; 3]> = const { std::cell::RefCell::new([[[0; 2]; 3]; 3]) }; }

fn install() -> Option<Install> {
    let dir = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install)?;
    dir.join("chitin.key").is_file().then(|| Install::open(dir).expect("the install opens"))
}

/// (models with a bump-mapped mesh whose rows were compared, vertices compared, vertices within 2e-2 of the row).
fn compare_models(install: &Install, limit: usize) -> (usize, usize, usize, Vec<String>) {
    let mdl_type = ResType::from_extension("mdl").unwrap();
    let mdx_type = ResType::from_extension("mdx").unwrap();
    let archives: Vec<Archive> = install.archive_paths().unwrap().iter().map(|p| Archive::open(p).expect("archive opens")).collect();
    let (mut models, mut vertices, mut close) = (0, 0, 0);
    let mut worst = Vec::new();
    for archive in install.bifs.iter().chain(&archives) {
        let mut mdx: HashMap<String, Vec<u8>> = HashMap::new();
        for e in archive.entries.iter().filter(|e| e.restype == mdx_type) {
            mdx.insert(e.file_name().to_ascii_lowercase().replace(".mdx", ""), archive.read(e).unwrap());
        }
        for e in archive.entries.iter().filter(|e| e.restype == mdl_type) {
            let name = e.file_name().to_ascii_lowercase().replace(".mdl", "");
            let Some(rows) = mdx.get(&name) else { continue };
            let Ok(model) = Model::parse(&archive.read(e).unwrap(), rows) else { continue };
            let mut counted = false;
            for node in &model.nodes {
                let Some(mesh) = node.mesh() else { continue };
                let data = &mesh.vertex_data;
                if data.tangent_spaces[0].len() != mesh.vertices.len() || mesh.vertices.is_empty() || data.uvs[0].len() != mesh.vertices.len() {
                    continue;
                }
                let verts: Vec<TangentVertex> =
                    mesh.vertices.iter().zip(&data.uvs[0]).map(|(p, uv)| TangentVertex { position: *p, uv: *uv }).collect();
                let faces: Vec<TangentFace> = mesh
                    .faces
                    .iter()
                    .map(|f| TangentFace { corners: f.vertices.map(|v| v as i16), normal: f.normal, smoothing: 0xffff_ffff })
                    .collect();
                let Ok(basis) = tangent_space_basis(&verts, &faces) else { continue };
                let mut node_close = 0;
                let mut node_total = 0;
                for (i, b) in basis.iter().enumerate() {
                    let Some(b) = b else { continue };
                    let stored: Vec<f32> = data.tangent_spaces[0][i].iter().flat_map(|v| *v).collect();
                    node_total += 1;
                    for t in 0..3 {
                        for m in 0..3 {
                            let near = (0..3).all(|k| (b[3 * t + k] - stored[3 * m + k]).abs() < 2e-2);
                            let neg = (0..3).all(|k| (b[3 * t + k] + stored[3 * m + k]).abs() < 2e-2);
                            if near { TRIPLES.with(|c| c.borrow_mut()[t][m][0] += 1); }
                            if neg { TRIPLES.with(|c| c.borrow_mut()[t][m][1] += 1); }
                        }
                    }
                    if b.iter().zip(&stored).all(|(a, s)| (a - s).abs() < 2e-2) {
                        node_close += 1;
                    }
                }
                vertices += node_total;
                close += node_close;
                if !counted {
                    models += 1;
                    counted = true;
                }
                if node_total > 0 && node_close * 2 < node_total && worst.len() < 5 {
                    worst.push(format!("{name}/{}: {node_close} of {node_total} within 2e-2", node.name));
                }
            }
            if models >= limit {
                return (models, vertices, close, worst);
            }
        }
    }
    (models, vertices, close, worst)
}

#[test]
fn the_shipped_bump_mapped_rows_agree_with_flow() {
    let Some(install) = install() else {
        eprintln!("skipped: no KOTOR II install");
        return;
    };
    let (models, vertices, close, worst) = compare_models(&install, 400);
    eprintln!("{models} models, {vertices} vertices, {close} within 2e-2 of the stored basis; weak: {worst:?}");
    TRIPLES.with(|c| eprintln!("mine x stored (same, negated): {:?}", c.borrow()));
    assert!(models > 0, "the install has bump-mapped models");
    assert!(vertices > 0);
    // The same order as the rows (first, second, third), and the right direction for over 40% of the
    // vertices with every face in one smoothing group (the rest are the toolset's smoothing groups,
    // mirrored uvs and degenerate faces); the other pairings stay under 1%.
    TRIPLES.with(|c| {
        let c = c.borrow();
        for t in 0..3 {
            for m in 0..3 {
                let n = (c[t][m][0] + c[t][m][1]) as usize;
                if t == m {
                    assert!(n * 10 > vertices * 4, "vector {t}: {n} of {vertices}");
                } else {
                    assert!(n * 100 < vertices, "vector {t} against stored {m}: {n} of {vertices}");
                }
            }
        }
    });
}
