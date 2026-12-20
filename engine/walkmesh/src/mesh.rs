//! A room walkmesh's tables, borrowed: from a parsed file, or straight from the game's own
//! CSWRoomSurfaceMesh in memory (whose tables point into the loaded .wok, laid out as the
//! file is).
//!
//! Every lookup is checked: the game indexes its tables without checks, and a broken mesh in
//! memory must make a query decline (`Bad`), never panic inside the game.

use tsl_formats::bwm::{AabbNode, PerimeterEdge, Vec3, Walkmesh};

use crate::geometry::{add, r, sub, w};

/// The mesh isn't as the queries expect (an index past its table, a cycle in the tree): the
/// caller should let the game answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bad;

impl std::fmt::Display for Bad {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the walkmesh isn't as the engine's queries expect (an index outside its table)")
    }
}

impl std::error::Error for Bad {}

pub type Checked<T> = Result<T, Bad>;

/// Where an object's walkmesh stands (a door's or placeable's, its vertices in its own
/// coordinates): CSWCollisionMesh the object's position, an offset (the file
/// header's position, which LoadMeshBinary copies), the orientation (a quaternion: w, x
/// y, z). A mesh in area coordinates (every room's) ignores it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub position: Vec3,
    pub offset: Vec3,
    pub orientation: [f32; 4],
}

impl Placement {
    /// No rotation (w = 1), at the origin, with the file's offset.
    pub fn unplaced(offset: Vec3) -> Placement {
        Placement { position: [0.0; 3], offset, orientation: [1.0, 0.0, 0.0, 0.0] }
    }

    /// The engine skips the rotation for a quaternion whose w is 1 or -1 (its flag is
    /// set and never cleared).
    fn identity(w: f32) -> bool {
        w == 1.0 || w == -1.0
    }

    /// : a point into the mesh's coordinates: less the position, turned back by the
    /// orientation (its conjugate, w negated), less the offset.
    pub fn to_local(&self, point: Vec3) -> Vec3 {
        let [qw, x, y, z] = self.orientation;
        // `fmul` by -1, as the engine does (a NaN keeps its sign, as negation wouldn't).
        #[allow(clippy::neg_multiply)]
        let back = r(w(qw) * -1.0);
        let d = sub(point, self.position);
        let turned = if Self::identity(back) { d } else { rotate(back, x, y, z, d) };
        sub(turned, self.offset)
    }

    /// : a height into the mesh's coordinates (less the position's and the
    /// offset's heights; the orientation is taken to turn only about z).
    pub fn height_to_local(&self, z: f32) -> f32 {
        r(w(z) - w(self.position[2]) - w(self.offset[2]))
    }

    /// CSWCollisionMesh::LocalToWorld: a point of the mesh into area coordinates:
    /// plus the offset, turned by the orientation, plus the position.
    pub fn to_world(&self, point: Vec3) -> Vec3 {
        let [qw, x, y, z] = self.orientation;
        let t = add(point, self.offset);
        let turned = if Self::identity(qw) { t } else { rotate(qw, x, y, z, t) };
        add(self.position, turned)
    }

    /// : a direction of the mesh into area coordinates (turned by the
    /// orientation).
    pub fn rotate(&self, v: Vec3) -> Vec3 {
        let [qw, x, y, z] = self.orientation;
        if Self::identity(qw) { v } else { rotate(qw, x, y, z, v) }
    }
}

/// The rotation by the quaternion (qw, x, y, z) as the engine writes it out: each product of
/// two components stored as a float, then each output `vz * c + (vy * b + vx * a)`.
fn rotate(qw: f32, x: f32, y: f32, z: f32, v: Vec3) -> Vec3 {
    let p = |a: f32, b: f32| w(r(w(a) * w(b)));
    let (xx, yy, zz) = (p(x, x), p(y, y), p(z, z));
    let (xy, xz, xw) = (p(x, y), p(x, z), p(x, qw));
    let (yz, yw, zw) = (p(y, z), p(y, qw), p(z, qw));
    let [vx, vy, vz] = v.map(w);
    [
        r(vz * ((yw + xz) * 2.0) + (vy * ((xy - zw) * 2.0) + vx * (1.0 - (zz + yy) * 2.0))),
        r(vz * ((yz - xw) * 2.0) + (vy * (1.0 - (zz + xx) * 2.0) + vx * ((zw + xy) * 2.0))),
        r(vz * (1.0 - (yy + xx) * 2.0) + (vy * ((xw + yz) * 2.0) + vx * ((xz - yw) * 2.0))),
    ]
}

#[derive(Clone, Copy, Debug)]
pub struct MeshRef<'a> {
    /// The vertices are in area coordinates (the header's type is nonzero), as every room
    /// walkmesh's are; otherwise they are the object's own, placed by `placement`.
    pub world_space: bool,
    pub placement: Placement,
    /// The walkable faces (the first ones): CSWCollisionMesh.
    pub walkable: usize,
    pub vertices: &'a [Vec3],
    pub faces: &'a [[u32; 3]],
    pub materials: &'a [u32],
    pub normals: &'a [Vec3],
    pub distances: &'a [f32],
    pub aabbs: &'a [AabbNode],
    pub aabb_root: u32,
    /// One entry per walkable face (the first faces).
    pub adjacency: &'a [[i32; 3]],
    pub edges: &'a [PerimeterEdge],
    pub perimeters: &'a [u32],
}

impl<'a> From<&'a Walkmesh> for MeshRef<'a> {
    fn from(mesh: &'a Walkmesh) -> MeshRef<'a> {
        MeshRef {
            world_space: mesh.in_world_space(),
            placement: Placement::unplaced(mesh.position),
            walkable: mesh.adjacency.len(),
            vertices: &mesh.vertices,
            faces: &mesh.faces,
            materials: &mesh.materials,
            normals: &mesh.normals,
            distances: &mesh.distances,
            aabbs: &mesh.aabbs,
            aabb_root: mesh.aabb_root,
            adjacency: &mesh.adjacency,
            edges: &mesh.edges,
            perimeters: &mesh.perimeters,
        }
    }
}

impl<'a> MeshRef<'a> {
    pub fn walkable_faces(&self) -> usize {
        self.walkable
    }

    /// The mesh placed: an object's walkmesh where the object stands.
    pub fn placed(self, placement: Placement) -> MeshRef<'a> {
        MeshRef { placement, ..self }
    }

    pub fn vertex(&self, index: u32) -> Checked<Vec3> {
        self.vertices.get(index as usize).copied().ok_or(Bad)
    }

    /// The face's corners.
    pub fn triangle(&self, face: usize) -> Checked<[Vec3; 3]> {
        let [a, b, c] = *self.faces.get(face).ok_or(Bad)?;
        Ok([self.vertex(a)?, self.vertex(b)?, self.vertex(c)?])
    }

    pub fn material(&self, face: usize) -> Checked<u32> {
        self.materials.get(face).copied().ok_or(Bad)
    }

    pub fn normal(&self, face: usize) -> Checked<Vec3> {
        self.normals.get(face).copied().ok_or(Bad)
    }

    pub fn distance(&self, face: usize) -> Checked<f32> {
        self.distances.get(face).copied().ok_or(Bad)
    }

    pub fn node(&self, index: i32) -> Checked<&'a AabbNode> {
        usize::try_from(index).ok().and_then(|i| self.aabbs.get(i)).ok_or(Bad)
    }

    /// The vertex a perimeter edge starts at: vertex `side` of face `edge / 3`, read as the
    /// engine does, as entry `edge` of the flat face-index table.
    pub fn edge_start(&self, edge: usize) -> Checked<Vec3> {
        let side = self.edges.get(edge).ok_or(Bad)?.edge as usize;
        let index = *self.faces.get(side / 3).ok_or(Bad)?.get(side % 3).ok_or(Bad)?;
        self.vertex(index)
    }
}
