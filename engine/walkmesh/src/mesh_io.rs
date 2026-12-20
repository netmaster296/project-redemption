//! Every array is a value here: `None` in a
//! word slot is a heap word nothing wrote. What would make the engine read such a word into a result
//! read or write outside an array, or ask allocator for more than [`MAX_ARRAY_BYTES`] is a
//! [`Decline`]; no shipped walkmesh does any of it.

use crate::geometry::{add, dot, r, sub, w};
use crate::mesh::Placement;
use crate::surface_mesh::Decline;
use crate::SurfaceMaterials;

/// Two points (a box's min and max, an edge's ends).
pub type Corners = ([u32; 3], [u32; 3]);

/// A heap word: None when nothing wrote it.
pub type Word = Option<u32>;

/// The largest array the setters may allocate (bytes): the heap gives the engine more, no walkmesh needs it.
pub const MAX_ARRAY_BYTES: u64 = 1 << 26;

/// "BWM V1.0", the header's first eight bytes.
pub const MAGIC: &[u8; 8] = b"BWM V1.0";
/// The header SaveBinaryMesh writes (CSWWalkMeshHeader, 0x88 bytes).
pub const HEADER: usize = 0x88;
/// A room's AABB node (0x2c bytes, 11 words).
pub type AabbWords = [u32; 11];

/// CSWRoomSurfaceMesh's dispatch table and CSWCollisionMesh's.
pub const ROOM_VTABLE: u32 = 0x0099_83b4;
pub const COLLISION_VTABLE: u32 = 0x0099_6980;
/// The resource types CSWRoomSurfaceMesh's constructor hands CSWCollisionMesh's: the text model
/// and the room walkmesh.
pub const TYPE_MDL: u16 = 0x7d2;
pub const TYPE_WOK: u16 = 0x7e0;

/// return_minus_one: the collision mesh's material masks (every material).
pub fn return_minus_one() -> u32 {
    u32::MAX
}

/// A CExoArrayList (data +0, count +4, allocated +8).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ExoList<T> {
    pub items: Vec<T>,
    pub allocated: u32,
}

impl<T: Clone> ExoList<T> {
    pub fn new() -> ExoList<T> {
        ExoList { items: Vec::new(), allocated: 0 }
    }

    pub fn add(&mut self, item: T) {
        if self.items.len() as u32 == self.allocated {
            self.allocated = if self.allocated == 0 { 16 } else { self.allocated << 1 };
        }
        self.items.push(item);
    }
}

/// The CSWCollisionMesh fields its functions read and write.
#[derive(Clone, Debug, PartialEq)]
pub struct CollisionMesh {
    /// +4: nonzero for a mesh in area coordinates (the BWM type; TransformToWorld sets it).
    pub world: u32,
    /// : the resref (CResRef, 16 bytes).
    pub resref: [u8; 16],
    /// : the CResBWM a binary load keeps (an opaque handle).
    pub res: u32,
    /// the object's position, the offset (the header's position), the orientation
    /// (w, x, y, z).
    pub position: [u32; 3],
    pub offset: [u32; 3],
    pub orientation: [u32; 4],
    pub binary_type: u16,
    pub text_type: u16,
    /// : loaded from a binary walkmesh (the arrays are the file's).
    pub binary: u32,
    pub vertex_count: u32,
    pub vertices: Option<Vec<[u32; 3]>>,
    pub face_count: u32,
    pub walkable: u32,
    pub faces: Option<Vec<[Word; 3]>>,
    pub materials: Option<Vec<Word>>,
    pub normals: Option<Vec<[u32; 3]>>,
    pub distances: Option<Vec<Word>>,
    pub use_positions: [[u32; 3]; 2],
}

fn f(v: [u32; 3]) -> [f32; 3] {
    v.map(f32::from_bits)
}

fn bits(v: [f32; 3]) -> [u32; 3] {
    v.map(f32::to_bits)
}

/// An array of `n` entries of `size` bytes, if operator new would give it.
fn array_size(n: u32, size: u64) -> Result<usize, Decline> {
    // the engine asks for 0xffffffff when n * size overflows 32 bits; allocator throws.
    let bytes = n as u64 * size;
    if bytes > u32::MAX as u64 || bytes > MAX_ARRAY_BYTES {
        return Err(Decline::Allocation);
    }
    Ok(n as usize)
}

impl CollisionMesh {
    /// CSWCollisionMesh::CSWCollisionMesh(text type, binary type): no resref, at the origin
    /// w = 1, no arrays, no use positions.
    pub fn new(text_type: u16, binary_type: u16) -> CollisionMesh {
        CollisionMesh {
            world: 0,
            resref: [0; 16],
            res: 0,
            position: [0; 3],
            offset: [0; 3],
            orientation: [1.0f32.to_bits(), 0, 0, 0],
            binary_type,
            text_type,
            binary: 0,
            vertex_count: 0,
            vertices: None,
            face_count: 0,
            walkable: 0,
            faces: None,
            materials: None,
            normals: None,
            distances: None,
            use_positions: [[0; 3]; 2],
        }
    }

    /// GetResourceForWalkMesh: a copy of the resref (CResRef::operator=).
    pub fn resource_for_walk_mesh(&self) -> [u8; 16] {
        self.resref
    }

    pub fn destroy(&mut self) -> Destroyed {
        let out = if self.binary == 0 { Destroyed::FreedArrays } else { Destroyed::ReleasedResource(self.res) };
        self.vertices = None;
        self.faces = None;
        self.materials = None;
        self.normals = None;
        self.distances = None;
        if self.binary != 0 {
            self.res = 0;
        }
        out
    }

    pub fn load_text_base(&mut self) -> u32 {
        self.binary = 0;
        1
    }

    /// CSWCollisionMesh::SetTriangleCount: = n and a
    /// new zeroed array of n vertices (the old one left).
    pub fn set_vertex_count(&mut self, n: u32) -> Result<(), Decline> {
        self.vertex_count = n;
        let n = array_size(n, 12)?;
        self.vertices = Some(vec![[0; 3]; n]);
        Ok(())
    }

    /// CSWCollisionMesh::SetVertexCount: = n and, unless
    /// the mesh was loaded binary, new face (n * 3 words), material and distance arrays as the heap
    /// gives them and a zeroed normal array.
    pub fn set_face_count(&mut self, n: u32) -> Result<(), Decline> {
        self.face_count = n;
        if self.binary != 0 {
            return Ok(());
        }
        // n * 3 wraps in 32 bits before the byte count is taken.
        let faces = array_size(n.wrapping_mul(3), 4)? / 3;
        let materials = array_size(n, 4)?;
        let normals = array_size(n, 12)?;
        self.faces = Some(vec![[None; 3]; faces]);
        self.materials = Some(vec![None; materials]);
        self.distances = Some(vec![None; materials]);
        self.normals = Some(vec![[0; 3]; normals]);
        Ok(())
    }

    fn placement(&self) -> Placement {
        let [qw, x, y, z] = self.orientation.map(f32::from_bits);
        Placement { position: f(self.position), offset: f(self.offset), orientation: [qw, x, y, z] }
    }

    /// CSWCollisionMesh::LocalToWorld: the point unchanged for a mesh in area coordinates
    /// (+4), else plus the offset, turned, plus the position.
    pub fn local_to_world(&self, point: [u32; 3]) -> [u32; 3] {
        if self.world != 0 { point } else { bits(self.placement().to_world(f(point))) }
    }

    /// : a point into the mesh's coordinates.
    pub fn world_to_local(&self, point: [u32; 3]) -> [u32; 3] {
        if self.world != 0 { point } else { bits(self.placement().to_local(f(point))) }
    }

    fn vertex(&self, index: i64) -> Result<[u32; 3], Decline> {
        let vertices = self.vertices.as_ref().ok_or(Decline::NullArray)?;
        usize::try_from(index).ok().and_then(|i| vertices.get(i)).copied().ok_or(Decline::OutOfRange)
    }

    fn face_word(&self, flat: i64) -> Result<u32, Decline> {
        let faces = self.faces.as_ref().ok_or(Decline::NullArray)?;
        let i = usize::try_from(flat).map_err(|_| Decline::OutOfRange)?;
        let face = faces.get(i / 3).ok_or(Decline::OutOfRange)?;
        face[i % 3].ok_or(Decline::UnwrittenArray)
    }

    /// CSWCollisionMesh::ComputeMeshNormals: for a mesh not loaded binary, each face's
    /// normal and plane distance (minus dotProd of the normal and the
    /// first corner).
    pub fn compute_normals(&mut self) -> Result<(), Decline> {
        if self.binary != 0 {
            return Ok(());
        }
        let mut i: i32 = 0;
        while i < self.face_count as i32 {
            let flat = i as i64 * 3;
            let a = f(self.vertex(self.face_word(flat)? as i32 as i64)?);
            let b = f(self.vertex(self.face_word(flat + 1)? as i32 as i64)?);
            let c = f(self.vertex(self.face_word(flat + 2)? as i32 as i64)?);
            let normal = triangle_normal(a, b, c);
            let normals = self.normals.as_mut().ok_or(Decline::NullArray)?;
            *normals.get_mut(i as usize).ok_or(Decline::OutOfRange)? = bits(normal);
            // dotProd stores its sum as a float; fchs; fstp.
            let distance = -dot(normal, a);
            let distances = self.distances.as_mut().ok_or(Decline::NullArray)?;
            *distances.get_mut(i as usize).ok_or(Decline::OutOfRange)? = Some(distance.to_bits());
            i += 1;
        }
        Ok(())
    }

    /// CSWCollisionMesh::GetMeshBoundingBox: (min, max) over the vertices in area
    /// coordinates (LocalToWorld of each), None when is null or there are none (the outputs left).
    pub fn bounding_box(&self) -> Result<Option<Corners>, Decline> {
        if self.vertices.is_none() {
            return Ok(None);
        }
        let mut out: Option<([f32; 3], [f32; 3])> = None;
        let mut i: i32 = 0;
        while i < self.vertex_count as i32 {
            let v = f(self.local_to_world(self.vertex(i as i64)?));
            out = Some(match out {
                None => (v, v),
                Some((mut lo, mut hi)) => {
                    for k in 0..3 {
                        if hi[k] < v[k] {
                            hi[k] = v[k];
                        }
                        if lo[k] > v[k] {
                            lo[k] = v[k];
                        }
                    }
                    (lo, hi)
                }
            });
            i += 1;
        }
        Ok(out.map(|(lo, hi)| (bits(lo), bits(hi))))
    }

    /// CSWCollisionMesh::GetMeshOutline: the box of the vertices as stored, its four
    /// corners at the lowest height ((min x, max y), (min x, min y), (max x, min y), (max x, max y))
    /// each through LocalToWorld. With null: None, the outputs untouched; with no vertices the
    /// corners of a zero box.
    pub fn outline(&self) -> Result<Option<[[u32; 3]; 4]>, Decline> {
        if self.vertices.is_none() {
            return Ok(None);
        }
        let (mut lo, mut hi) = ([0f32; 3], [0f32; 3]);
        let mut i: i32 = 0;
        while i < self.vertex_count as i32 {
            let v = f(self.vertex(i as i64)?);
            if i == 0 {
                lo = v;
                hi = v;
            } else {
                for k in 0..3 {
                    if hi[k] < v[k] {
                        hi[k] = v[k];
                    }
                    if lo[k] > v[k] {
                        lo[k] = v[k];
                    }
                }
            }
            i += 1;
        }
        let corners = [[lo[0], hi[1], lo[2]], [lo[0], lo[1], lo[2]], [hi[0], lo[1], lo[2]], [hi[0], hi[1], lo[2]]];
        Ok(Some(corners.map(|c| self.local_to_world(bits(c)))))
    }

    /// / : face `face`'s three vertex indices, None (the outputs left) when
    /// `face` is not below (a signed compare: a negative face reads before the array: declined).
    pub fn face_indices(&self, face: i32) -> Result<Option<[u32; 3]>, Decline> {
        if face >= self.face_count as i32 {
            return Ok(None);
        }
        let flat = face as i64 * 3;
        Ok(Some([self.face_word(flat)?, self.face_word(flat + 1)?, self.face_word(flat + 2)?]))
    }

    pub fn world_vertex(&self, index: i32) -> Result<Option<[u32; 3]>, Decline> {
        if self.vertices.is_none() || index >= self.vertex_count as i32 {
            return Ok(None);
        }
        Ok(Some(self.local_to_world(self.vertex(index as i64)?)))
    }

    /// CSWCollisionMesh::TransformToWorld: for a mesh not loaded binary, = the
    /// position, +4 = 1, and each vertex becomes `(vertex + offset) + position` (operator*
    /// twice, each sum a float).
    pub fn transform_to_world(&mut self, position: [u32; 3]) -> Result<(), Decline> {
        if self.binary != 0 {
            return Ok(());
        }
        self.position = position;
        self.world = 1;
        let (offset, position) = (f(self.offset), f(position));
        let mut i: i32 = 0;
        while i < self.vertex_count as i32 {
            let v = f(self.vertex(i as i64)?);
            let moved = add(add(v, offset), position);
            self.vertices.as_mut().ok_or(Decline::NullArray)?[i as usize] = bits(moved);
            i += 1;
        }
        Ok(())
    }

    /// CSWCollisionMesh::RenderMesh(?, color, other color): the faces it would draw, each
    /// with the color it picks (the first when the face's material is in the walkable mask, dispatch table
    /// ) and its corners from (None where that leaves its output). The shipped exe
    /// draws nothing with them; `draw` gets them.
    pub fn render_selection(&self, walkable_mask: u32, color: u32, other: u32, draw: &mut dyn FnMut(u32, [Option<[u32; 3]>; 3])) -> Result<(), Decline> {
        if self.face_count == 0 {
            return Ok(());
        }
        let mut i: i32 = 0;
        while i < self.face_count as i32 {
            if let Some(face) = self.face_indices(i)?
                && !face.contains(&u32::MAX)
            {
                let materials = self.materials.as_ref().ok_or(Decline::NullArray)?;
                let material = materials.get(i as usize).copied().ok_or(Decline::OutOfRange)?.ok_or(Decline::UnwrittenArray)?;
                let picked = if material & walkable_mask == 0 { other } else { color };
                let corner = |k: usize| self.world_vertex(face[k] as i32);
                draw(picked, [corner(0)?, corner(1)?, corner(2)?]);
            }
            i += 1;
        }
        Ok(())
    }

    /// CSWCollisionMesh::LoadMeshBinary over the file `data` (the CResBWM's data and header
    /// are both its start): = 1, the type, the use positions, the position, the counts and the
    /// arrays at the header's offsets. An array past
    /// the file's end is declined.
    pub fn load_binary(&mut self, data: &[u8]) -> Result<u32, Decline> {
        self.binary = 1;
        let h = |at: usize| word(data, at);
        self.world = h(8)?;
        self.use_positions = [vec3_at(data, 0xc)?, vec3_at(data, 0x18)?];
        self.vertex_count = h(0x48)?;
        self.offset = vec3_at(data, 0x3c)?;
        self.vertices = Some(table(data, h(0x4c)?, self.vertex_count, 12, vec3_at)?);
        self.face_count = h(0x50)?;
        self.walkable = h(0x70)?;
        let n = self.face_count;
        self.faces = Some(table(data, h(0x54)?, n, 12, |d, at| Ok(vec3_at(d, at)?.map(Some)))?);
        self.materials = Some(table(data, h(0x58)?, n, 4, |d, at| Ok(Some(word(d, at)?)))?);
        self.normals = Some(table(data, h(0x5c)?, n, 12, vec3_at)?);
        self.distances = Some(table(data, h(0x60)?, n, 4, |d, at| Ok(Some(word(d, at)?)))?);
        Ok(1)
    }
}

pub fn triangle_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let second = sub(c, b);
    let first = sub(b, a);
    let n = [
        r(w(second[2]) * w(first[1]) - w(second[1]) * w(first[2])),
        r(w(second[0]) * w(first[2]) - w(second[2]) * w(first[0])),
        r(w(second[1]) * w(first[0]) - w(second[0]) * w(first[1])),
    ];
    let squares = r((w(n[0]) * w(n[0]) + w(n[1]) * w(n[1])) + w(n[2]) * w(n[2]));
    let m = r(w(squares).sqrt());
    if m == 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let inverse = r(1.0 / w(m));
    n.map(|c| r(w(inverse) * w(c)))
}

/// What a destructor released.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destroyed {
    /// A text mesh: its five arrays freed.
    FreedArrays,
    /// A binary mesh: the pointers cleared and its CResBWM released.
    ReleasedResource(u32),
}

fn word(data: &[u8], at: usize) -> Result<u32, Decline> {
    data.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).ok_or(Decline::OutOfRange)
}

fn vec3_at(data: &[u8], at: usize) -> Result<[u32; 3], Decline> {
    Ok([word(data, at)?, word(data, at + 4)?, word(data, at + 8)?])
}

fn table<T>(data: &[u8], at: u32, n: u32, size: usize, read: impl Fn(&[u8], usize) -> Result<T, Decline>) -> Result<Vec<T>, Decline> {
    let n = array_size(n, size as u64)?;
    (0..n).map(|i| read(data, at as usize + i * size)).collect()
}

/// CSWWalkMeshHeader::CSWWalkMeshHeader: words 3 to 17 (the four use
/// positions and the position) zeroed, the rest as the stack had it (None).
pub fn walk_mesh_header() -> [Word; HEADER / 4] {
    std::array::from_fn(|i| if (3..18).contains(&i) { Some(0) } else { None })
}

/// What SaveBinaryMesh did: its answer and the file it left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// 1 written; 0 the file could not be created; -1 (0xffffffff) a binary mesh, or the file exists.
    pub answer: u32,
    pub file: Option<Vec<u8>>,
}

fn push_words(out: &mut Vec<u8>, words: impl IntoIterator<Item = u32>) {
    for w in words {
        out.extend_from_slice(&w.to_le_bytes());
    }
}

fn written<T: Copy>(array: &Option<Vec<T>>, n: usize) -> Result<&[T], Decline> {
    if n == 0 {
        return Ok(&[]);
    }
    // fwrite with a null buffer and a count: the CRT's invalid parameter handler.
    let array = array.as_ref().ok_or(Decline::NullArray)?;
    array.get(..n).ok_or(Decline::OutOfRange)
}

fn known(w: Word) -> Result<u32, Decline> {
    w.ok_or(Decline::UnwrittenArray)
}

pub fn save_collision(mesh: &CollisionMesh, exists: bool, creatable: bool) -> Result<Saved, Decline> {
    if mesh.binary != 0 || exists {
        return Ok(Saved { answer: u32::MAX, file: None });
    }
    if !creatable {
        return Ok(Saved { answer: 0, file: None });
    }
    let mut header = [0u32; HEADER / 4];
    header[0] = u32::from_le_bytes(MAGIC[..4].try_into().unwrap());
    header[1] = u32::from_le_bytes(MAGIC[4..].try_into().unwrap());
    header[2] = mesh.world;
    header[3..6].copy_from_slice(&mesh.use_positions[0]);
    header[6..9].copy_from_slice(&mesh.use_positions[1]);
    header[15..18].copy_from_slice(&mesh.offset);
    header[0x48 / 4] = mesh.vertex_count;
    header[0x50 / 4] = mesh.face_count;
    header[0x70 / 4] = mesh.walkable;
    let mut body = Vec::new();
    let at = |body: &Vec<u8>| (HEADER + body.len()) as u32;
    header[0x4c / 4] = at(&body);
    for v in written(&mesh.vertices, mesh.vertex_count as usize)? {
        push_words(&mut body, *v);
    }
    header[0x54 / 4] = at(&body);
    let n = mesh.face_count as usize;
    // fwrite(faces, 4, n * 3): the count wraps as the game's imul does.
    let face_words = mesh.face_count.wrapping_mul(3) as usize;
    let faces = written(&mesh.faces, face_words.div_ceil(3))?;
    for k in 0..face_words {
        push_words(&mut body, [known(faces[k / 3][k % 3])?]);
    }
    header[0x58 / 4] = at(&body);
    for m in written(&mesh.materials, n)? {
        push_words(&mut body, [known(*m)?]);
    }
    header[0x5c / 4] = at(&body);
    for v in written(&mesh.normals, n)? {
        push_words(&mut body, *v);
    }
    header[0x60 / 4] = at(&body);
    for d in written(&mesh.distances, n)? {
        push_words(&mut body, [known(*d)?]);
    }
    let mut file = Vec::new();
    push_words(&mut file, header);
    file.extend(body);
    Ok(Saved { answer: 1, file: Some(file) })
}

/// The CSWRoomSurfaceMesh fields past CSWCollisionMesh.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomSurfaceMesh {
    pub mesh: CollisionMesh,
    /// : walkable * 3 neighbours (face * 3 + side, or -1).
    pub adjacency: Option<Vec<i32>>,
    /// the perimeter edges {face * 3 + side, room beyond}, set from a file.
    pub edges: ExoList<[u32; 2]>,
    pub edges_set: u32,
    pub perimeters: ExoList<u32>,
    pub perimeters_set: u32,
    pub aabbs: ExoList<AabbWords>,
    pub aabbs_set: u32,
    /// the AABB root.
    pub aabb_root: u32,
    pub masks: [u32; 4],
}

impl RoomSurfaceMesh {
    /// CSWRoomSurfaceMesh::CSWRoomSurfaceMesh: CSWCollisionMesh(0x7d2, 0x7e0), every list
    /// empty and unset, no adjacency, and the masks from surfacemat.2da's first 32 rows (LineOfSight
    /// Walk and WalkCheck equal to 1; every bit for all). The root is not written: 0 here.
    pub fn new(materials: &SurfaceMaterials) -> RoomSurfaceMesh {
        let m = materials.masks;
        RoomSurfaceMesh {
            mesh: CollisionMesh::new(TYPE_MDL, TYPE_WOK),
            adjacency: None,
            edges: ExoList::new(),
            edges_set: 0,
            perimeters: ExoList::new(),
            perimeters_set: 0,
            aabbs: ExoList::new(),
            aabbs_set: 0,
            aabb_root: 0,
            masks: [m.line_of_sight, m.walkable, m.walk_check, m.all],
        }
    }

    pub fn masks(&self) -> crate::MaterialMasks {
        crate::MaterialMasks { line_of_sight: self.masks[0], walkable: self.masks[1], walk_check: self.masks[2], all: self.masks[3] }
    }

    /// ~CSWRoomSurfaceMesh: a text mesh frees its adjacency and, when unset, the edge and
    /// perimeter lists' blocks; a binary one forgets the file's tables; every list is then freed (the
    /// AABB list through / ) and ~CSWCollisionMesh runs.
    pub fn destroy(&mut self) -> Destroyed {
        self.adjacency = None;
        self.edges = ExoList::new();
        self.perimeters = ExoList::new();
        self.aabbs = ExoList::new();
        self.edges_set = 0;
        self.perimeters_set = 0;
        self.aabbs_set = 0;
        self.mesh.destroy()
    }

    pub fn load_binary(&mut self, data: &[u8]) -> Result<u32, Decline> {
        self.mesh.load_binary(data)?;
        let h = |at: usize| word(data, at);
        let walkable = self.mesh.walkable;
        self.adjacency = Some(table(data, h(0x74)?, walkable.wrapping_mul(3), 4, |d, at| Ok(word(d, at)? as i32))?);
        self.aabb_root = h(0x6c)?;
        if self.edges.items.is_empty() {
            let n = h(0x78)?;
            self.edges = ExoList { items: table(data, h(0x7c)?, n, 8, |d, at| Ok([word(d, at)?, word(d, at + 4)?]))?, allocated: n };
            self.edges_set = 1;
        }
        if self.aabbs.items.is_empty() {
            let n = h(0x64)?;
            self.aabbs = ExoList {
                items: table(data, h(0x68)?, n, 0x2c, |d, at| {
                    let mut node = [0u32; 11];
                    for (k, slot) in node.iter_mut().enumerate() {
                        *slot = word(d, at + 4 * k)?;
                    }
                    Ok(node)
                })?,
                allocated: n,
            };
            self.aabbs_set = 1;
        }
        if self.perimeters.items.is_empty() {
            let n = h(0x80)?;
            self.perimeters = ExoList { items: table(data, h(0x84)?, n, 4, word)?, allocated: n };
            self.perimeters_set = 1;
        }
        Ok(1)
    }

    /// CSWRoomSurfaceMesh::TransformToWorld: for a mesh not loaded binary, CSWCollisionMesh's
    /// then, with AABB nodes, TransformAABBToWorld from the root: each node's max
    /// then min moved as the vertices are, then its two children (-1 ends a branch).
    pub fn transform_to_world(&mut self, position: [u32; 3]) -> Result<(), Decline> {
        if self.mesh.binary != 0 {
            return Ok(());
        }
        self.mesh.transform_to_world(position)?;
        if !self.aabbs.items.is_empty() {
            let mut budget = self.aabbs.items.len() * 2 + 2;
            self.transform_aabb(self.aabb_root as i32, f(position), &mut budget)?;
        }
        Ok(())
    }

    fn transform_aabb(&mut self, node: i32, position: [f32; 3], budget: &mut usize) -> Result<(), Decline> {
        if node == -1 {
            return Ok(());
        }
        // A tree that loops would recurse until the stack overflows.
        *budget = budget.checked_sub(1).ok_or(Decline::OutOfRange)?;
        let offset = f(self.mesh.offset);
        let entry = usize::try_from(node).ok().and_then(|i| self.aabbs.items.get_mut(i)).ok_or(Decline::OutOfRange)?;
        let max = add(add(f([entry[3], entry[4], entry[5]]), offset), position);
        entry[3..6].copy_from_slice(&bits(max));
        let min = add(add(f([entry[0], entry[1], entry[2]]), offset), position);
        entry[0..3].copy_from_slice(&bits(min));
        let (left, right) = (entry[9] as i32, entry[10] as i32);
        self.transform_aabb(left, position, budget)?;
        self.transform_aabb(right, position, budget)
    }
}

pub fn save_room(room: &RoomSurfaceMesh, exists: bool, creatable: bool) -> Result<Saved, Decline> {
    let saved = save_collision(&room.mesh, exists, creatable)?;
    if saved.answer != 1 {
        return Ok(saved);
    }
    let mut file = saved.file.expect("a file once written");
    let mut header: Vec<u32> = file[..HEADER].chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
    header[0x64 / 4] = room.aabbs.items.len() as u32;
    header[0x68 / 4] = file.len() as u32;
    header[0x6c / 4] = room.aabb_root;
    for node in &room.aabbs.items {
        push_words(&mut file, *node);
    }
    let walkable = header[0x70 / 4];
    header[0x74 / 4] = file.len() as u32;
    let adjacency = written(&room.adjacency, walkable.wrapping_mul(3) as usize)?;
    push_words(&mut file, adjacency.iter().map(|&s| s as u32));
    header[0x78 / 4] = room.edges.items.len() as u32;
    header[0x7c / 4] = file.len() as u32;
    for e in &room.edges.items {
        push_words(&mut file, *e);
    }
    header[0x80 / 4] = room.perimeters.items.len() as u32;
    header[0x84 / 4] = file.len() as u32;
    push_words(&mut file, room.perimeters.items.iter().copied());
    let mut start = Vec::new();
    push_words(&mut start, header);
    file[..HEADER].copy_from_slice(&start);
    Ok(Saved { answer: 1, file: Some(file) })
}

/// What CSWCollisionMesh::LoadMesh asks of the resource manager and of the mesh's own virtuals, in
/// the game's order.
pub trait MeshResources {
    /// The mesh's virtual (the binary walkmesh's resref; a door's GetResourceForBinaryWalkMesh).
    fn binary_resref(&mut self) -> [u8; 16];
    /// The mesh's virtual (GetResourceForWalkMesh: the text model's resref).
    fn text_resref(&mut self) -> [u8; 16];
    /// CExoResMan::Exists(resref, type, 0).
    fn exists(&mut self, resref: &[u8; 16], restype: u16) -> bool;
    /// CExoResMan::GetResObject: the resource's CRes, or None.
    fn res_object(&mut self, resref: &[u8; 16], restype: u16) -> Option<u32>;
    /// `new CResBWM` (0x38 bytes) or `new CResMDL` (0x34) and CExoResMan::SetResObject.
    fn new_res(&mut self, resref: &[u8; 16], restype: u16, binary: bool) -> u32;
    /// CRes::Demand.
    fn demand(&mut self, res: u32) -> bool;
    /// CResBWM::IsBinary.
    fn is_binary(&mut self, res: u32) -> bool;
    fn load_text(&mut self, res: u32) -> u32;
    /// The mesh's virtual (LoadMeshBinary) with the CResBWM.
    fn load_binary(&mut self, res: u32) -> u32;
    /// CRes::Release, then CExoResMan::Dump(1).
    fn release(&mut self, res: u32);
}

/// CSWCollisionMesh::LoadMesh(text only): the binary walkmesh when it exists (its CRes
/// made if there is none, demanded; a text one goes to LoadMeshText and is released; a binary one is
/// released unanswered (0) when `text_only`, else loaded with = 1 and kept ); otherwise
/// the text model, when it exists, through LoadMeshText. 1 when nothing ran.
pub fn load_mesh(mesh: &mut CollisionMesh, text_only: bool, io: &mut dyn MeshResources) -> u32 {
    let mut answer = 1;
    let resref = io.binary_resref();
    if io.exists(&resref, mesh.binary_type) {
        let res = match io.res_object(&resref, mesh.binary_type) {
            Some(res) => res,
            None => io.new_res(&resref, mesh.binary_type, true),
        };
        if io.demand(res) {
            if !io.is_binary(res) {
                mesh.binary = 0;
                answer = io.load_text(res);
                io.release(res);
            } else if text_only {
                io.release(res);
                return 0;
            } else {
                mesh.binary = 1;
                answer = io.load_binary(res);
                mesh.res = res;
            }
        }
        return answer;
    }
    let resref = io.text_resref();
    if io.exists(&resref, mesh.text_type) {
        let res = match io.res_object(&resref, mesh.text_type) {
            Some(res) => res,
            None => io.new_res(&resref, mesh.text_type, false),
        };
        if io.demand(res) {
            mesh.binary = 0;
            answer = io.load_text(res);
            io.release(res);
        }
    }
    answer
}

pub fn room_load_mesh(placeholder: u32, mesh: &mut CollisionMesh, text_only: bool, io: &mut dyn MeshResources) -> u32 {
    if placeholder != 0 {
        return 0;
    }
    load_mesh(mesh, text_only, io)
}

pub fn room_compute_normals(placeholder: u32, mesh: &mut CollisionMesh) -> Result<(), Decline> {
    if placeholder == 0 { mesh.compute_normals() } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MaterialMasks;

    fn bwm_floor() -> Vec<u8> {
        let mut t = crate::test_mesh::square(0.0, 0.0, |_, _| 0.0, crate::test_mesh::STONE).to_vec();
        t.extend(crate::test_mesh::square(1.0, 0.0, |_, _| 0.0, crate::test_mesh::NONWALK));
        crate::test_mesh::room(&t, |_, _| -1).write()
    }

    #[test]
    fn the_constructor_leaves_w_one_and_no_arrays() {
        let m = CollisionMesh::new(TYPE_MDL, TYPE_WOK);
        assert_eq!(m.orientation, [0x3f80_0000, 0, 0, 0]);
        assert_eq!((m.text_type, m.binary_type, m.binary, m.vertices.is_none()), (0x7d2, 0x7e0, 0, true));
    }

    #[test]
    fn the_setters_size_their_arrays_as_named_backwards() {
        let mut m = CollisionMesh::new(TYPE_MDL, TYPE_WOK);
        m.set_vertex_count(4).unwrap();
        m.set_face_count(2).unwrap();
        assert_eq!((m.vertex_count, m.vertices.as_ref().unwrap().len(), m.face_count), (4, 4, 2));
        assert_eq!(m.faces.as_ref().unwrap()[1], [None; 3]);
        assert_eq!(m.normals.as_ref().unwrap()[1], [0; 3]);
        // A binary mesh keeps its arrays.
        m.binary = 1;
        m.set_face_count(9).unwrap();
        assert_eq!((m.face_count, m.faces.as_ref().unwrap().len()), (9, 2));
        assert_eq!(m.set_vertex_count(0x2000_0000), Err(Decline::Allocation));
    }

    #[test]
    fn binary_load_then_save_gives_the_files_layout_back() {
        let data = bwm_floor();
        let mut room = RoomSurfaceMesh::new(&SurfaceMaterials::from_masks(MaterialMasks { walkable: 2, walk_check: 2, line_of_sight: 0, all: u32::MAX }));
        assert_eq!(room.load_binary(&data), Ok(1));
        assert_eq!((room.mesh.binary, room.edges_set, room.aabbs_set, room.perimeters_set), (1, 1, 1, 1));
        // A binary mesh is never saved.
        assert_eq!(save_room(&room, false, true).unwrap().answer, u32::MAX);
        room.mesh.binary = 0;
        assert_eq!(save_room(&room, true, true).unwrap(), Saved { answer: u32::MAX, file: None });
        assert_eq!(save_room(&room, false, false).unwrap(), Saved { answer: 0, file: None });
        let saved = save_room(&room, false, true).unwrap();
        assert_eq!(saved.answer, 1);
        // The test mesh is laid out as the game's files are: the save writes the same bytes, except the
        // header words the engine leaves zero.
        let mut expected = data.clone();
        expected[0x24..0x3c].fill(0);
        assert_eq!(saved.file.unwrap(), expected);
    }

    #[test]
    fn normals_are_the_triangles_and_distances_their_planes() {
        let mut m = CollisionMesh::new(TYPE_MDL, TYPE_WOK);
        m.set_vertex_count(3).unwrap();
        m.vertices = Some(vec![bits([0.0, 0.0, 2.0]), bits([1.0, 0.0, 2.0]), bits([0.0, 1.0, 2.0])]);
        m.set_face_count(1).unwrap();
        m.faces = Some(vec![[Some(0), Some(1), Some(2)]]);
        m.compute_normals().unwrap();
        assert_eq!(f(m.normals.unwrap()[0]), [0.0, 0.0, 1.0]);
        assert_eq!(m.distances.unwrap()[0], Some((-2.0f32).to_bits()));
    }

    #[test]
    fn the_outline_is_four_low_corners_and_the_box_is_world() {
        let mut m = CollisionMesh::new(TYPE_MDL, TYPE_WOK);
        m.vertices = Some(vec![bits([1.0, 5.0, 3.0]), bits([-2.0, 0.5, 7.0])]);
        m.vertex_count = 2;
        m.position = bits([10.0, 0.0, 0.0]);
        let o = m.outline().unwrap().unwrap();
        assert_eq!(o.map(f), [[8.0, 5.0, 3.0], [8.0, 0.5, 3.0], [11.0, 0.5, 3.0], [11.0, 5.0, 3.0]]);
        assert_eq!(m.bounding_box().unwrap().map(|(a, b)| (f(a), f(b))), Some(([8.0, 0.5, 3.0], [11.0, 5.0, 7.0])));
        m.vertices = None;
        assert_eq!((m.outline().unwrap(), m.bounding_box().unwrap()), (None, None));
    }

    #[test]
    fn transform_moves_vertices_once_and_sets_world() {
        let mut m = CollisionMesh::new(TYPE_MDL, TYPE_WOK);
        m.vertices = Some(vec![bits([1.0, 2.0, 3.0])]);
        m.vertex_count = 1;
        m.offset = bits([0.5, 0.0, 0.0]);
        m.transform_to_world(bits([10.0, 20.0, 30.0])).unwrap();
        assert_eq!((f(m.vertices.as_ref().unwrap()[0]), m.world), ([11.5, 22.0, 33.0], 1));
        // In area coordinates now: LocalToWorld leaves points alone.
        assert_eq!(m.local_to_world(bits([1.0, 1.0, 1.0])), bits([1.0, 1.0, 1.0]));
    }

    struct Res {
        log: Vec<String>,
        binary_exists: bool,
        binary: bool,
    }

    impl MeshResources for Res {
        fn binary_resref(&mut self) -> [u8; 16] {
            self.log.push("binary resref".into());
            [b'b'; 16]
        }
        fn text_resref(&mut self) -> [u8; 16] {
            self.log.push("text resref".into());
            [b't'; 16]
        }
        fn exists(&mut self, r: &[u8; 16], t: u16) -> bool {
            self.log.push(format!("exists {} {t:#x}", r[0] as char));
            if r[0] == b'b' { self.binary_exists } else { true }
        }
        fn res_object(&mut self, _: &[u8; 16], _: u16) -> Option<u32> {
            None
        }
        fn new_res(&mut self, _: &[u8; 16], _: u16, binary: bool) -> u32 {
            self.log.push(format!("new {binary}"));
            7
        }
        fn demand(&mut self, _: u32) -> bool {
            true
        }
        fn is_binary(&mut self, _: u32) -> bool {
            self.binary
        }
        fn load_text(&mut self, _: u32) -> u32 {
            self.log.push("text".into());
            5
        }
        fn load_binary(&mut self, _: u32) -> u32 {
            self.log.push("binary".into());
            6
        }
        fn release(&mut self, _: u32) {
            self.log.push("release".into());
        }
    }

    #[test]
    fn load_mesh_takes_the_binary_walkmesh_first() {
        let mut m = CollisionMesh::new(TYPE_MDL, TYPE_WOK);
        let mut io = Res { log: vec![], binary_exists: true, binary: true };
        assert_eq!(load_mesh(&mut m, false, &mut io), 6);
        assert_eq!((m.binary, m.res), (1, 7));
        assert_eq!(io.log, ["binary resref", "exists b 0x7e0", "new true", "binary"]);
        let mut io = Res { log: vec![], binary_exists: true, binary: true };
        assert_eq!(load_mesh(&mut m, true, &mut io), 0);
        let mut io = Res { log: vec![], binary_exists: true, binary: false };
        assert_eq!(load_mesh(&mut m, false, &mut io), 5);
        assert_eq!(m.binary, 0);
        let mut io = Res { log: vec![], binary_exists: false, binary: false };
        assert_eq!(load_mesh(&mut m, false, &mut io), 5);
        assert_eq!(io.log, ["binary resref", "exists b 0x7e0", "text resref", "exists t 0x7d2", "new false", "text", "release"]);
        assert_eq!(room_load_mesh(1, &mut m, false, &mut io), 0);
    }

    #[test]
    fn the_header_constructor_zeroes_the_positions_only() {
        let h = walk_mesh_header();
        assert_eq!((h[2], h[3], h[17], h[18]), (None, Some(0), Some(0), None));
    }
}
