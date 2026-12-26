//! BWM V1.0 walkmeshes: the collision surfaces of area rooms (.wok), placeables (.pwk) and
//! doors (.dwk). The engine uses the file in place (CSWCollisionMesh::LoadMeshBinary at
//! and CSWRoomSurfaceMesh::LoadMeshBinary at point straight into the
//! loaded bytes), so this layout is also the engine's in-memory layout.
//!
//! A room walkmesh also carries what the engine's queries need: an AABB tree over its faces
//! for segment tests, which faces neighbour each walkable face, and the walkable area's
//! perimeter, whose edges name the room on the other side. Placeable and door walkmeshes
//! only have the triangles.

use crate::bytes::{Reader, slice};
use crate::{Result, bad};

pub type Vec3 = [f32; 3];

const MAGIC: &[u8; 8] = b"BWM V1.0";
const HEADER_SIZE: usize = 136;
const AABB_NODE_SIZE: usize = 44;

/// `mesh_type` of an area room walkmesh.
pub const AREA_MESH: u32 = 1;

#[derive(Clone, Debug, PartialEq)]
pub struct Walkmesh {
    /// 1 for area rooms, whose vertices are in area coordinates as stored; 0 for placeables
    /// and doors, whose vertices are relative to the object. The engine treats any nonzero
    /// value as "already in world space".
    pub mesh_type: u32,
    /// Where a creature stands to use a placeable or pass a door (one point per side),
    /// relative to the object.
    pub use_positions: [Vec3; 2],
    /// The same points in the coordinates the model was exported in; the engine never
    /// reads them.
    pub world_use_positions: [Vec3; 2],
    /// Added to every vertex of an object walkmesh before the object's own rotation and
    /// position are applied. Room walkmeshes have a value here too, but it is unused.
    pub position: Vec3,
    pub vertices: Vec<Vec3>,
    /// Triangles as indices into `vertices`, counter-clockwise seen from above. The walkable
    /// faces come first: the first `adjacency.len` faces.
    pub faces: Vec<[u32; 3]>,
    /// Per face: its row in surfacemat.2da.
    pub materials: Vec<u32>,
    /// Per face: its unit normal.
    pub normals: Vec<Vec3>,
    /// Per face: the plane's distance term, so that `dot(normal, p) + distance = 0` on the face.
    pub distances: Vec<f32>,
    /// Bounding-box tree over the faces (rooms only).
    pub aabbs: Vec<AabbNode>,
    /// The tree's root node.
    pub aabb_root: u32,
    /// Per walkable face, per side (side k runs from vertex k to vertex k+1): the side of the
    /// neighbouring walkable face it touches, as `face * 3 + side`, or -1.
    pub adjacency: Vec<[i32; 3]>,
    /// The walkable area's outline, as loops of edges each starting where the previous one
    /// ended (rooms only).
    pub edges: Vec<PerimeterEdge>,
    /// Where each loop of `edges` ends: the index one past its last edge.
    pub perimeters: Vec<u32>,
}

/// Laid out as in the file (44 bytes), which is also how the engine reads it in memory.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct AabbNode {
    pub min: Vec3,
    pub max: Vec3,
    /// The face this leaf holds, or -1 for an inner node.
    pub face: i32,
    /// Always 4 in the game's files; the engine initializes it to 4 and never reads it.
    pub unknown: u32,
    /// The axis the node's children were split on (1 = x, 2 = y, 4 = z; 0 for leaves). The
    /// engine's segment test can visit children in a direction-dependent order with it, but
    /// every caller passes a zero direction mask.
    pub split_axis: u32,
    /// Child node indices, or -1. The engine visits `children[1]` first.
    pub children: [i32; 2],
}

/// Laid out as in the file (8 bytes), which is also how the engine reads it in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct PerimeterEdge {
    /// The face side this edge is, as `face * 3 + side`; it runs from that face's vertex
    /// `side` to the next perimeter edge's start.
    pub edge: u32,
    /// The room (index into the area's layout) on the other side of the edge, or -1.
    pub transition: i32,
}

impl Walkmesh {
    pub fn parse(data: &[u8]) -> Result<Walkmesh> {
        if data.get(..8) != Some(MAGIC) {
            return Err(bad("not a BWM V1.0 walkmesh"));
        }
        let mut r = Reader::at(data, 8);
        let mesh_type = r.u32()?;
        let use_positions = [vec3(&mut r)?, vec3(&mut r)?];
        let world_use_positions = [vec3(&mut r)?, vec3(&mut r)?];
        let position = vec3(&mut r)?;
        let vertex_count = r.usize()?;
        let vertices_at = r.usize()?;
        let face_count = r.usize()?;
        let faces_at = r.usize()?;
        let materials_at = r.usize()?;
        let normals_at = r.usize()?;
        let distances_at = r.usize()?;
        let aabb_count = r.usize()?;
        let aabbs_at = r.usize()?;
        let aabb_root = r.u32()?;
        let walkable_count = r.usize()?;
        let adjacency_at = r.usize()?;
        let edge_count = r.usize()?;
        let edges_at = r.usize()?;
        let perimeter_count = r.usize()?;
        let perimeters_at = r.usize()?;

        let mut t = table(data, "vertices", vertices_at, vertex_count, 12)?;
        let vertices = (0..vertex_count).map(|_| vec3(&mut t)).collect::<Result<Vec<_>>>()?;
        let mut t = table(data, "faces", faces_at, face_count, 12)?;
        let faces = (0..face_count).map(|_| Ok([t.u32()?, t.u32()?, t.u32()?])).collect::<Result<Vec<_>>>()?;
        let mut t = table(data, "materials", materials_at, face_count, 4)?;
        let materials = (0..face_count).map(|_| t.u32()).collect::<Result<Vec<_>>>()?;
        let mut t = table(data, "normals", normals_at, face_count, 12)?;
        let normals = (0..face_count).map(|_| vec3(&mut t)).collect::<Result<Vec<_>>>()?;
        let mut t = table(data, "plane distances", distances_at, face_count, 4)?;
        let distances = (0..face_count).map(|_| t.f32()).collect::<Result<Vec<_>>>()?;
        let mut t = table(data, "AABB tree", aabbs_at, aabb_count, AABB_NODE_SIZE)?;
        let aabbs = (0..aabb_count)
            .map(|_| {
                Ok(AabbNode {
                    min: vec3(&mut t)?,
                    max: vec3(&mut t)?,
                    face: t.u32()? as i32,
                    unknown: t.u32()?,
                    split_axis: t.u32()?,
                    children: [t.u32()? as i32, t.u32()? as i32],
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let mut t = table(data, "adjacency", adjacency_at, walkable_count, 12)?;
        let adjacency = (0..walkable_count)
            .map(|_| Ok([t.u32()? as i32, t.u32()? as i32, t.u32()? as i32]))
            .collect::<Result<Vec<_>>>()?;
        let mut t = table(data, "perimeter edges", edges_at, edge_count, 8)?;
        let edges = (0..edge_count)
            .map(|_| Ok(PerimeterEdge { edge: t.u32()?, transition: t.u32()? as i32 }))
            .collect::<Result<Vec<_>>>()?;
        let mut t = table(data, "perimeters", perimeters_at, perimeter_count, 4)?;
        let perimeters = (0..perimeter_count).map(|_| t.u32()).collect::<Result<Vec<_>>>()?;

        let mesh = Walkmesh {
            mesh_type,
            use_positions,
            world_use_positions,
            position,
            vertices,
            faces,
            materials,
            normals,
            distances,
            aabbs,
            aabb_root,
            adjacency,
            edges,
            perimeters,
        };
        mesh.check_indices()?;
        Ok(mesh)
    }

    /// Rejects indices that point outside their tables, so the queries can index freely.
    fn check_indices(&self) -> Result<()> {
        let (vertices, faces, nodes) = (self.vertices.len(), self.faces.len(), self.aabbs.len());
        if let Some(i) = self.faces.iter().position(|f| f.iter().any(|&v| v as usize >= vertices)) {
            return Err(bad(format!("BWM: face {i} uses a vertex past the {vertices} there are")));
        }
        if self.adjacency.len() > faces {
            return Err(bad(format!("BWM: {} walkable faces but only {faces} faces", self.adjacency.len())));
        }
        let side_ok = |side: i32| side == -1 || (side >= 0 && (side as usize) < faces * 3);
        if let Some(i) = self.adjacency.iter().position(|a| !a.iter().all(|&s| side_ok(s))) {
            return Err(bad(format!("BWM: walkable face {i} has a neighbour past the faces")));
        }
        let node_ok = |n: i32| n == -1 || (n >= 0 && (n as usize) < nodes);
        for (i, node) in self.aabbs.iter().enumerate() {
            let face_ok = node.face == -1 || (node.face >= 0 && (node.face as usize) < faces);
            let inner_ok = node.face != -1 || node.children.iter().all(|&c| c >= 0);
            if !face_ok || !node.children.iter().all(|&c| node_ok(c)) || !inner_ok {
                return Err(bad(format!("BWM: AABB node {i} points outside the faces or nodes")));
            }
        }
        if nodes > 0 {
            if self.aabb_root as usize >= nodes {
                return Err(bad(format!("BWM: AABB root {} past the {nodes} nodes", self.aabb_root)));
            }
            // Reject any cycle in the AABB graph via iterative 3-color DFS (0=unvisited, 1=visiting, 2=done).
            let mut state = vec![0u8; nodes];
            let mut stack: Vec<(usize, bool)> = Vec::new();
            for start in 0..nodes {
                if state[start] != 0 {
                    continue;
                }
                stack.push((start, false));
                while let Some((u, exiting)) = stack.pop() {
                    if exiting {
                        state[u] = 2;
                        continue;
                    }
                    if state[u] == 2 {
                        continue;
                    }
                    if state[u] == 1 {
                        return Err(bad(format!("BWM: AABB tree contains a cycle through node {u}")));
                    }
                    state[u] = 1;
                    stack.push((u, true));
                    let node = &self.aabbs[u];
                    if node.face == -1 {
                        for &c in &node.children {
                            if c >= 0 {
                                let ci = c as usize;
                                if state[ci] == 1 {
                                    return Err(bad(format!("BWM: AABB tree contains a cycle through node {ci}")));
                                }
                                if state[ci] == 0 {
                                    stack.push((ci, false));
                                }
                            }
                        }
                    }
                }
            }
            // Also guard against exponential DAG sharing reachable from `aabb_root`.
            let max_visits = nodes.saturating_mul(2);
            let mut visits = 0usize;
            let mut walk = vec![self.aabb_root as usize];
            while let Some(u) = walk.pop() {
                visits += 1;
                if visits > max_visits {
                    return Err(bad("BWM: AABB tree DAG exceeds node visit budget"));
                }
                let node = &self.aabbs[u];
                if node.face == -1 {
                    for &c in &node.children {
                        if c >= 0 {
                            walk.push(c as usize);
                        }
                    }
                }
            }
        }
        if let Some(i) = self.edges.iter().position(|e| e.edge as usize >= faces * 3) {
            return Err(bad(format!("BWM: perimeter edge {i} names a face past the {faces} there are")));
        }
        let mut start = 0;
        for &end in &self.perimeters {
            if end < start || end as usize > self.edges.len() {
                return Err(bad(format!("BWM: perimeter ending at edge {end} is out of order or range")));
            }
            start = end;
        }
        Ok(())
    }

    /// Whether the vertices are in area coordinates rather than relative to an object.
    pub fn in_world_space(&self) -> bool {
        self.mesh_type != 0
    }

    /// How many faces are walkable (they come first in `faces`).
    pub fn walkable_faces(&self) -> usize {
        self.adjacency.len()
    }

    /// The face's corners.
    pub fn triangle(&self, face: usize) -> [Vec3; 3] {
        self.faces[face].map(|v| self.vertices[v as usize])
    }

    /// The start of a perimeter edge: vertex `side` of face `edge / 3`.
    pub fn edge_start(&self, edge: usize) -> Vec3 {
        let side = self.edges[edge].edge as usize;
        self.vertices[self.faces[side / 3][side % 3] as usize]
    }

    /// The smallest box holding every vertex, or None if there are none.
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let first = *self.vertices.first()?;
        Some(self.vertices.iter().fold((first, first), |(lo, hi), v| {
            (std::array::from_fn(|i| lo[i].min(v[i])), std::array::from_fn(|i| hi[i].max(v[i])))
        }))
    }

    /// The file's bytes, laid out as the game's files are: the header, then vertices, faces,
    /// materials, normals, plane distances, AABB nodes, adjacency, edges and perimeters, each
    /// straight after the last. Object walkmeshes leave the room-only offsets 0.
    pub fn write(&self) -> Vec<u8> {
        let bits = |v: &Vec3| v.map(f32::to_bits);
        let mut body: Vec<u32> = Vec::new();
        let mut section = |words: Vec<u32>| {
            let offset = HEADER_SIZE + 4 * body.len();
            body.extend(words);
            offset as u32
        };
        let vertices_at = section(self.vertices.iter().flat_map(bits).collect());
        let faces_at = section(self.faces.iter().flatten().copied().collect());
        let materials_at = section(self.materials.clone());
        let normals_at = section(self.normals.iter().flat_map(bits).collect());
        let distances_at = section(self.distances.iter().map(|d| d.to_bits()).collect());
        let nodes = self.aabbs.iter().flat_map(|n| {
            let tail = [n.face as u32, n.unknown, n.split_axis, n.children[0] as u32, n.children[1] as u32];
            bits(&n.min).into_iter().chain(bits(&n.max)).chain(tail)
        });
        let aabbs_at = section(nodes.collect());
        let adjacency_at = section(self.adjacency.iter().flatten().map(|&side| side as u32).collect());
        let edges_at = section(self.edges.iter().flat_map(|e| [e.edge, e.transition as u32]).collect());
        let perimeters_at = section(self.perimeters.clone());
        let room_only = |offset: u32| if self.in_world_space() { offset } else { 0 };

        let mut header = vec![self.mesh_type];
        header.extend(self.use_positions.iter().chain(&self.world_use_positions).chain([&self.position]).flat_map(bits));
        header.extend([
            self.vertices.len() as u32,
            vertices_at,
            self.faces.len() as u32,
            faces_at,
            materials_at,
            normals_at,
            distances_at,
            self.aabbs.len() as u32,
            room_only(aabbs_at),
            self.aabb_root,
            self.adjacency.len() as u32,
            room_only(adjacency_at),
            self.edges.len() as u32,
            room_only(edges_at),
            self.perimeters.len() as u32,
            room_only(perimeters_at),
        ]);
        let mut out = MAGIC.to_vec();
        out.extend(header.iter().chain(&body).flat_map(|w| w.to_le_bytes()));
        out
    }
}

/// `count` records of `size` bytes at `at`, or an error naming `what` if they run past the end.
fn table<'a>(data: &'a [u8], what: &str, at: usize, count: usize, size: usize) -> Result<Reader<'a>> {
    let len = count.checked_mul(size).ok_or_else(|| bad(format!("BWM {what}: count {count} too large")))?;
    Ok(Reader::new(slice(data, at, len, &format!("BWM {what}"))?))
}

fn vec3(r: &mut Reader) -> Result<Vec3> {
    Ok([r.f32()?, r.f32()?, r.f32()?])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2x1 room floor: two walkable triangles sharing the diagonal, one perimeter loop of
    /// four edges, and a three-node AABB tree.
    pub(crate) fn floor() -> Walkmesh {
        Walkmesh {
            mesh_type: AREA_MESH,
            use_positions: [[0.0; 3]; 2],
            world_use_positions: [[0.0; 3]; 2],
            position: [0.0; 3],
            vertices: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
            faces: vec![[0, 1, 2], [0, 2, 3]],
            materials: vec![4, 4],
            normals: vec![[0.0, 0.0, 1.0]; 2],
            distances: vec![0.0; 2],
            aabbs: vec![
                AabbNode { min: [0.0, 0.0, 0.0], max: [2.0, 1.0, 0.0], face: -1, unknown: 4, split_axis: 1, children: [1, 2] },
                AabbNode { min: [0.0, 0.0, 0.0], max: [2.0, 1.0, 0.0], face: 0, unknown: 4, split_axis: 0, children: [-1, -1] },
                AabbNode { min: [0.0, 0.0, 0.0], max: [2.0, 1.0, 0.0], face: 1, unknown: 4, split_axis: 0, children: [-1, -1] },
            ],
            aabb_root: 0,
            adjacency: vec![[-1, -1, 3], [2, -1, -1]],
            edges: vec![
                PerimeterEdge { edge: 0, transition: -1 },
                PerimeterEdge { edge: 1, transition: 3 },
                PerimeterEdge { edge: 4, transition: -1 },
                PerimeterEdge { edge: 5, transition: -1 },
            ],
            perimeters: vec![4],
        }
    }

    #[test]
    fn round_trip() {
        let mesh = floor();
        let bytes = mesh.write();
        assert_eq!(&bytes[..8], MAGIC);
        let again = Walkmesh::parse(&bytes).unwrap();
        assert_eq!(again, mesh);
        assert_eq!(again.write(), bytes);
        assert_eq!(again.walkable_faces(), 2);
        assert_eq!(again.edge_start(2), [2.0, 1.0, 0.0]);
        assert_eq!(again.bounds(), Some(([0.0, 0.0, 0.0], [2.0, 1.0, 0.0])));
    }

    #[test]
    fn object_meshes_leave_room_offsets_zero() {
        let mut mesh = floor();
        mesh.mesh_type = 0;
        (mesh.aabbs, mesh.adjacency, mesh.edges, mesh.perimeters) = (vec![], vec![], vec![], vec![]);
        let bytes = mesh.write();
        let offset = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        assert_eq!([offset(0x68), offset(0x74), offset(0x7c), offset(0x84)], [0, 0, 0, 0]);
        assert_eq!(Walkmesh::parse(&bytes).unwrap(), mesh);
    }

    #[test]
    fn rejects_out_of_range_indices() {
        let mut mesh = floor();
        mesh.faces[1][2] = 9;
        assert!(Walkmesh::parse(&mesh.write()).is_err());
        let mut mesh = floor();
        mesh.aabbs[0].children[1] = 7;
        assert!(Walkmesh::parse(&mesh.write()).is_err());
        let mut mesh = floor();
        mesh.perimeters = vec![5];
        assert!(Walkmesh::parse(&mesh.write()).is_err());
        assert!(Walkmesh::parse(&floor().write()[..100]).is_err());
    }

    #[test]
    fn rejects_cyclic_aabb_tree() {
        // Self-cycle [0, 0] on root node.
        let mut mesh = floor();
        mesh.aabbs[0].children = [0, 0];
        let err = Walkmesh::parse(&mesh.write()).unwrap_err().to_string();
        assert!(err.contains("cycle"), "{err}");

        // 2-node cycle 0 -> 1 -> 0.
        let mut mesh = floor();
        mesh.aabbs[1].face = -1;
        mesh.aabbs[1].children = [0, 2];
        let err = Walkmesh::parse(&mesh.write()).unwrap_err().to_string();
        assert!(err.contains("cycle"), "{err}");
    }
}
