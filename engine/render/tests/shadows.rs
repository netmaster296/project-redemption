//! Creature shadows on the real install's 301NAR.
//! Skipped without a KOTOR II install.

use std::path::PathBuf;

use tsl_formats::mdl::{MeshKind, Part};
use tsl_render::area::{Area, ObjectKind};
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};
use tsl_render::scene::Scene;

fn install() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install)?;
    dir.join("chitin.key").is_file().then_some(dir)
}

fn nar() -> Option<(Area, Scene)> {
    let root = install()?;
    let mut res = Resources::new(&root, Some("301nar"), DEFAULT_TEXTURE_PACK).unwrap();
    let area = Area::load(&mut res, "301nar", true).unwrap();
    let scene = Scene::build(&mut res, &area, 3.0);
    Some((area, scene))
}

/// PartSkin::Project builds nothing while is 0, and nothing writes it, so
/// no skin casts; trimesh-family parts cast when flagged "shadow" or "beaming". 301NAR's creatures
/// have shadow-flagged skins (the bodies), which must not be among the casters, while their
/// shadow-flagged bone meshes are.
#[test]
fn skins_never_cast() {
    let Some((_, scene)) = nar() else { return };
    let creatures: Vec<usize> = (0..scene.instances.len()).filter(|&i| scene.instances[i].placed.kind == ObjectKind::Creature).collect();
    assert!(!creatures.is_empty());
    let mut flagged_skins = 0;
    let mut flagged_trimeshes = 0;
    for &i in &creatures {
        for node in &scene.instances[i].model.nodes {
            if let Part::Mesh(mesh) = &node.part {
                match mesh.kind {
                    MeshKind::Skin(_) if mesh.shadow => flagged_skins += 1,
                    MeshKind::TriMesh | MeshKind::Dangly(_) if mesh.shadow || mesh.beaming => flagged_trimeshes += 1,
                    _ => {}
                }
            }
        }
    }
    assert!(flagged_skins > 0, "301NAR's bodies have shadow-flagged skins");
    assert!(flagged_trimeshes > 0, "and shadow-flagged bone meshes");
    assert!(scene.shadow_casters.iter().all(|c| c.skin.is_none()), "no skin casts");
    let creature_casters = scene.shadow_casters.iter().filter(|c| creatures.contains(&c.instance)).count();
    assert!(creature_casters > 0, "the bone meshes cast");
}

/// The player's instance is found by its object id after `--state` has moved and turned it (the
/// old whole-record comparison lost it, and with it every capture render's shadows).
#[test]
fn the_player_is_found_after_the_state_moves_it() {
    let Some((area, mut scene)) = nar() else { return };
    let (index, placed) = area.objects.iter().enumerate().find(|(_, p)| p.kind == ObjectKind::Creature && p.object.is_some()).expect("a creature");
    let found = scene.instance_of(placed).expect("found before");
    assert_eq!(scene.instances[found].placed, *placed);
    scene.instances[found].placed.position[0] += 1.0;
    scene.instances[found].placed.facing += 0.5;
    assert_ne!(scene.instances[found].placed, area.objects[index], "the record no longer equals the area's");
    assert_eq!(scene.instance_of(placed), Some(found));
}

/// The face table PartTriMesh::Project reads (node, 0x20 bytes a face: plane, neighbours
/// across edges 0..3, vertex indices) means what the projection takes it to mean, over every
/// casting mesh of 301NAR's creatures and placeables: the neighbour across edge k (vertex k to
/// vertex k+1) holds that edge the other way round (by position: the MDL splits vertices at
/// texture seams), and the plane's normal agrees with the winding.
#[test]
fn the_face_tables_of_the_casting_meshes_are_what_project_reads() {
    use std::collections::HashSet;
    let Some((_, scene)) = nar() else { return };
    let bits = |p: [f32; 3]| p.map(f32::to_bits);
    let (mut edges, mut mismatched, mut faces, mut flipped, mut open) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut seen = HashSet::new();
    for c in &scene.shadow_casters {
        let inst = &scene.instances[c.instance];
        let Part::Mesh(mesh) = &inst.model.nodes[c.node].part else { panic!("a caster is a mesh") };
        if !seen.insert((inst.placed.template.clone(), c.node)) {
            continue;
        }
        for (i, f) in mesh.faces.iter().enumerate() {
            faces += 1;
            let [a, b, cc] = f.vertices.map(|v| mesh.vertices[v as usize]);
            let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [cc[0] - a[0], cc[1] - a[1], cc[2] - a[2]]);
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            if n[0] * f.normal[0] + n[1] * f.normal[1] + n[2] * f.normal[2] < 0.0 {
                flipped += 1;
            }
            for k in 0..3 {
                let j = f.adjacent[k];
                if j == u16::MAX {
                    open += 1;
                    continue;
                }
                edges += 1;
                let (p, q) = (bits(mesh.vertices[f.vertices[k] as usize]), bits(mesh.vertices[f.vertices[(k + 1) % 3] as usize]));
                let back = mesh.faces.get(j as usize).is_some_and(|g| (0..3).any(|m| bits(mesh.vertices[g.vertices[m] as usize]) == q && bits(mesh.vertices[g.vertices[(m + 1) % 3] as usize]) == p));
                if !back || j as usize == i {
                    mismatched += 1;
                }
            }
        }
    }
    eprintln!("{faces} faces, {edges} edges with a neighbour ({mismatched} not mirrored), {open} open, {flipped} planes against the winding");
    assert!(faces > 0 && edges > 0);
    assert_eq!(mismatched, 0, "the neighbour across edge k holds that edge reversed");
    assert_eq!(flipped, 0, "the plane faces the way the winding does");
}

/// Over the same meshes, the volume of a light above the model: every strip index names a vertex
/// of the buffer, every pushed vertex lies on its ray from the light at the reach (or sits on its
/// near point), and the sides close: each edge of the near ring is shared by two triangles.
#[test]
fn the_volumes_of_the_casting_meshes_are_well_formed() {
    use tsl_render::projections::{normalize, project_trimesh, vector_magnitude};
    let Some((_, scene)) = nar() else { return };
    let mut built = 0;
    let mut seen = std::collections::HashSet::new();
    for c in &scene.shadow_casters {
        let inst = &scene.instances[c.instance];
        let Part::Mesh(mesh) = &inst.model.nodes[c.node].part else { panic!("a caster is a mesh") };
        if !seen.insert((inst.placed.template.clone(), c.node)) || mesh.vertices.is_empty() {
            continue;
        }
        // A light 3.4 above the mesh's average, in the mesh's own space.
        let light = [mesh.average[0] + 0.3, mesh.average[1] - 0.2, mesh.average[2] + 3.4];
        let reach = 6.5;
        let Some(p) = project_trimesh(&mesh.vertices, &mesh.faces, true, false, light, reach, [0.0, 0.0, -1.0, -5000.0]) else { continue };
        built += 1;
        assert_eq!(p.strip.len(), p.edges.len() * 6);
        assert!(p.strip.iter().all(|&i| (i as usize) < p.vertices.len()), "{}: an index past the buffer", inst.placed.template);
        let count = (p.vertices.len() - 2) / 2;
        for v in 0..count {
            let (near, far) = (p.vertices[v * 2], p.vertices[v * 2 + 1]);
            if near == far {
                continue;
            }
            let ray = normalize([near[0] - light[0], near[1] - light[1], near[2] - light[2]]);
            let want = [0, 1, 2].map(|i| light[i] + reach * ray[i]);
            assert_eq!(far, want, "{}: a pushed vertex is on its ray at the reach", inst.placed.template);
            assert!(vector_magnitude([far[0] - light[0], far[1] - light[1], far[2] - light[2]]) <= reach + 1e-3);
        }
    }
    assert!(built > 0, "some casting mesh has a silhouette");
}
