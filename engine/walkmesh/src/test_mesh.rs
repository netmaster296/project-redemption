//! Builds room walkmeshes for tests, laid out as the game's are: walkable faces first, an
//! AABB tree over the faces, adjacency between walkable faces, and the walkable area's
//! perimeter loops with the room beyond each edge.

use std::collections::HashMap;

use tsl_formats::bwm::{AREA_MESH, AabbNode, PerimeterEdge, Vec3, Walkmesh};

use crate::{MaterialMasks, SurfaceMaterials};

pub const STONE: u32 = 4;
pub const NONWALK: u32 = 7;
pub const TRANSPARENT: u32 = 8;

/// The vanilla surfacemat.2da masks for the materials the tests use.
pub fn materials() -> SurfaceMaterials {
    let bits = |rows: &[u32]| rows.iter().fold(0, |m, r| m | 1 << r);
    SurfaceMaterials::from_masks(MaterialMasks {
        walkable: bits(&[STONE]),
        walk_check: bits(&[STONE, NONWALK, TRANSPARENT]),
        line_of_sight: bits(&[STONE, NONWALK]),
        all: crate::ALL_MATERIALS,
    })
}

/// A room from triangles (counter-clockwise seen from above, or facing the way they should
/// block) and their materials. `transition` names the room beyond a perimeter edge from its
/// start and end points.
pub fn room(triangles: &[([Vec3; 3], u32)], transition: impl Fn(Vec3, Vec3) -> i32) -> Walkmesh {
    let walkable = |m: u32| materials().masks.walkable & 1 << m != 0;
    let mut sorted: Vec<&([Vec3; 3], u32)> = triangles.iter().collect();
    sorted.sort_by_key(|(_, m)| !walkable(*m));

    let mut vertices: Vec<Vec3> = Vec::new();
    let mut index = |v: Vec3| match vertices.iter().position(|&w| w == v) {
        Some(i) => i as u32,
        None => {
            vertices.push(v);
            vertices.len() as u32 - 1
        }
    };
    let faces: Vec<[u32; 3]> = sorted.iter().map(|(tri, _)| tri.map(&mut index)).collect();
    let materials: Vec<u32> = sorted.iter().map(|(_, m)| *m).collect();
    let walkable_count = materials.iter().filter(|&&m| walkable(m)).count();

    let mut normals = Vec::new();
    let mut distances = Vec::new();
    for f in &faces {
        let [a, b, c] = f.map(|v| vertices[v as usize].map(f64::from));
        let (u, w) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - b[0], c[1] - b[1], c[2] - b[2]]);
        let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let n = n.map(|c| c / len);
        normals.push(n.map(|c| c as f32));
        distances.push(-(n[0] * a[0] + n[1] * a[1] + n[2] * a[2]) as f32);
    }

    // Walkable faces' sides, keyed by their end points, to find neighbours.
    let side = |face: usize, k: usize| (faces[face][k], faces[face][(k + 1) % 3]);
    let mut sides: HashMap<(u32, u32), usize> = HashMap::new();
    for face in 0..walkable_count {
        for k in 0..3 {
            sides.insert(side(face, k), face * 3 + k);
        }
    }
    let adjacency: Vec<[i32; 3]> = (0..walkable_count)
        .map(|face| {
            std::array::from_fn(|k| {
                let (a, b) = side(face, k);
                sides.get(&(b, a)).map_or(-1, |&s| s as i32)
            })
        })
        .collect();

    // Perimeter loops: chain the sides without a neighbour, each starting where the last ended.
    let mut open: Vec<usize> = (0..walkable_count * 3).filter(|&s| adjacency[s / 3][s % 3] == -1).collect();
    let mut edges = Vec::new();
    let mut perimeters = Vec::new();
    while let Some(first) = open.first().copied() {
        let mut current = first;
        loop {
            open.retain(|&s| s != current);
            let (a, b) = side(current / 3, current % 3);
            let points = (vertices[a as usize], vertices[b as usize]);
            edges.push(PerimeterEdge { edge: current as u32, transition: transition(points.0, points.1) });
            match open.iter().position(|&s| side(s / 3, s % 3).0 == b) {
                Some(i) => current = open[i],
                None => break,
            }
        }
        perimeters.push(edges.len() as u32);
    }

    let mut aabbs = Vec::new();
    let all: Vec<usize> = (0..faces.len()).collect();
    build_tree(&all, &faces, &vertices, &mut aabbs);

    Walkmesh {
        mesh_type: AREA_MESH,
        use_positions: [[0.0; 3]; 2],
        world_use_positions: [[0.0; 3]; 2],
        position: [0.0; 3],
        vertices,
        faces,
        materials,
        normals,
        distances,
        aabbs,
        aabb_root: 0,
        adjacency,
        edges,
        perimeters,
    }
}

/// Appends a node for `faces` (splitting at the median along the box's longest axis) and its
/// subtree; returns its index.
fn build_tree(set: &[usize], faces: &[[u32; 3]], vertices: &[Vec3], nodes: &mut Vec<AabbNode>) -> i32 {
    let corners = || set.iter().flat_map(|&f| faces[f].map(|v| vertices[v as usize]));
    let min: Vec3 = std::array::from_fn(|i| corners().map(|v| v[i]).fold(f32::MAX, f32::min));
    let max: Vec3 = std::array::from_fn(|i| corners().map(|v| v[i]).fold(f32::MIN, f32::max));
    let at = nodes.len();
    nodes.push(AabbNode { min, max, face: set[0] as i32, unknown: 4, split_axis: 0, children: [-1, -1] });
    if set.len() > 1 {
        let axis = (0..3).max_by(|&a, &b| (max[a] - min[a]).total_cmp(&(max[b] - min[b]))).unwrap_or(0);
        let centre = |f: usize| faces[f].iter().map(|&v| vertices[v as usize][axis]).sum::<f32>();
        let mut order = set.to_vec();
        order.sort_by(|&a, &b| centre(a).total_cmp(&centre(b)));
        let (low, high) = order.split_at(order.len() / 2);
        let children = [build_tree(low, faces, vertices, nodes), build_tree(high, faces, vertices, nodes)];
        nodes[at] = AabbNode { min, max, face: -1, unknown: 4, split_axis: 1 << axis, children };
    }
    at as i32
}

/// Two triangles covering the square from (x, y) to (x + 1, y + 1), with corner heights
/// from `z`.
pub fn square(x: f32, y: f32, z: impl Fn(f32, f32) -> f32, material: u32) -> [([Vec3; 3], u32); 2] {
    let p = |dx: f32, dy: f32| [x + dx, y + dy, z(x + dx, y + dy)];
    [([p(0.0, 0.0), p(1.0, 0.0), p(1.0, 1.0)], material), ([p(0.0, 0.0), p(1.0, 1.0), p(0.0, 1.0)], material)]
}

/// Two rooms side by side. Room 0 ("flat") is a 4 x 4 floor at z = 0 from (0, 0) with a
/// non-walkable square at (2, 2)-(3, 3). Room 1 ("ramp") continues it from x = 4 to 8,
/// rising 0.5 per metre, with a wall at x = 7 from y = 2 to 4 (z 1.5 to 4.5) facing -x.
pub fn two_rooms() -> crate::Area {
    let mut flat = Vec::new();
    for x in 0..4 {
        for y in 0..4 {
            let material = if (x, y) == (2, 2) { NONWALK } else { STONE };
            flat.extend(square(x as f32, y as f32, |_, _| 0.0, material));
        }
    }
    let ramp_z = |x: f32, _: f32| (x - 4.0) * 0.5;
    let mut ramp = Vec::new();
    for x in 4..8 {
        for y in 0..4 {
            ramp.extend(square(x as f32, y as f32, ramp_z, STONE));
        }
    }
    let wall = |y: f32, z: f32| [7.0, y, z];
    ramp.push(([wall(2.0, 1.5), wall(2.0, 4.5), wall(4.0, 4.5)], NONWALK));
    ramp.push(([wall(2.0, 1.5), wall(4.0, 4.5), wall(4.0, 1.5)], NONWALK));

    let across_x4 = |other: i32| move |a: Vec3, b: Vec3| if a[0] == 4.0 && b[0] == 4.0 { other } else { -1 };
    let meshes = [("flat", room(&flat, across_x4(1))), ("ramp", room(&ramp, across_x4(0)))];
    let rooms = meshes
        .into_iter()
        .map(|(name, mesh)| {
            // Through the file format, so the meshes are ones the parser accepts.
            let mesh = Walkmesh::parse(&mesh.write()).unwrap();
            crate::Room { model: tsl_formats::ResRef::new(name), position: [0.0; 3], walkmesh: Some(mesh) }
        })
        .collect();
    crate::Area { rooms, materials: materials() }
}
