//! A mesh's MDX rows are followed by one more row whose position is (1e6, 1e6, 1e6) for
//! skins and (1e7, 1e7, 1e7) for every other mesh, in all of the game's files; the reader
//! doesn't need it, but a writer should add it.

use std::collections::HashSet;

use crate::bytes::{Reader, slice};
use crate::{Result, bad};

use super::{Game, NODE_AABB, NODE_ANIM, NODE_DANGLY, NODE_SABER, NODE_SKIN, Quat, Vec3, array, fixed_string, table, vec3};

const FACE_SIZE: usize = 32;
pub(super) const AABB_NODE_SIZE: usize = 40;
/// Offset that marks an MDX attribute the mesh doesn't have.
pub(super) const ABSENT: u32 = u32::MAX;

/// MDX row flags ([`VertexLayout::flags`]), one per attribute.
pub const MDX_POSITION: u32 = 0x1;
pub const MDX_UV: [u32; 4] = [0x2, 0x4, 0x8, 0x10];
pub const MDX_NORMAL: u32 = 0x20;
pub const MDX_COLOR: u32 = 0x40;
pub const MDX_TANGENT: [u32; 4] = [0x80, 0x100, 0x200, 0x400];

#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    /// The mesh header's two function-pointer words, as stored (they differ by node type).
    pub function_pointers: [u32; 2],
    pub faces: Vec<Face>,
    pub bounding_box: [Vec3; 2],
    pub radius: f32,
    /// The point the compiler stored as the mesh's average (often, not always, the mean of
    /// the vertices).
    pub average: Vec3,
    pub diffuse: Vec3,
    pub ambient: Vec3,
    pub transparency_hint: u32,
    /// The diffuse texture and the lightmap; "NULL" or empty for none.
    pub textures: [String; 2],
    /// How many of `textures` are used.
    pub texture_count: u16,
    /// Triangle lists of vertex indices (one per mesh in the game's files: the faces'
    /// corners in order), which the engine uploads as index buffers.
    pub index_lists: Vec<Vec<u16>>,
    /// Scrolling texture coordinates. The direction and jitter are uninitialised memory in
    /// the files when this is off.
    pub animate_uv: bool,
    pub uv_direction: [f32; 2],
    pub uv_jitter: f32,
    pub uv_jitter_speed: f32,
    pub lightmapped: bool,
    pub rotate_texture: bool,
    pub background_geometry: bool,
    pub shadow: bool,
    pub beaming: bool,
    pub render: bool,
    /// KOTOR II only: the dirt overlay, and whether hologram rendering hides the mesh.
    pub dirt_enabled: bool,
    pub dirt_texture: u16,
    pub dirt_coordinate_space: u16,
    pub hide_in_holograms: bool,
    pub total_area: f32,
    /// Where the mesh's rows are in the MDX, and their layout.
    pub mdx_offset: u32,
    pub layout: VertexLayout,
    /// Vertex positions, from the MDL (the MDX rows repeat them).
    pub vertices: Vec<Vec3>,
    /// The MDX rows.
    pub vertex_data: VertexData,
    pub kind: MeshKind,
}

/// A triangle (32 bytes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub normal: Vec3,
    /// The plane's distance term: `dot(normal, p) + distance = 0` on the face.
    pub distance: f32,
    /// For walkmesh (AABB) faces, the row in surfacemat.2da; other meshes carry other small
    /// numbers here.
    pub material: u32,
    /// The face across each edge, or 0xffff.
    pub adjacent: [u16; 3],
    pub vertices: [u16; 3],
}

/// Where each attribute sits in a vertex's MDX row: byte offsets, or None for attributes
/// the mesh lacks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VertexLayout {
    pub stride: u32,
    /// MDX_* bits, one per attribute present.
    pub flags: u32,
    pub position: Option<u32>,
    pub normal: Option<u32>,
    pub color: Option<u32>,
    pub uv: [Option<u32>; 4],
    pub tangent: [Option<u32>; 4],
}

impl VertexLayout {
    /// The MDX_* bits the present offsets imply.
    pub fn implied_flags(&self) -> u32 {
        let mut flags = 0;
        let mut set = |offset: Option<u32>, bit: u32| flags |= if offset.is_some() { bit } else { 0 };
        set(self.position, MDX_POSITION);
        set(self.normal, MDX_NORMAL);
        set(self.color, MDX_COLOR);
        for i in 0..4 {
            set(self.uv[i], MDX_UV[i]);
            set(self.tangent[i], MDX_TANGENT[i]);
        }
        flags
    }
}

/// Per-vertex attributes from the MDX; each is empty or has one entry per vertex.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VertexData {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    /// No mesh in the game has vertex colours.
    pub colors: Vec<Vec3>,
    pub uvs: [Vec<[f32; 2]>; 4],
    /// Bump-mapped meshes (water, some walls): a tangent-space basis per vertex, two tangent
    /// vectors and then the normal.
    pub tangent_spaces: [Vec<[Vec3; 3]>; 4],
    /// Skins only: up to four bones per vertex and how much each moves it.
    pub bone_weights: Vec<[f32; 4]>,
    /// Skins only: the bones as slots of [`Skin::bones`], stored as floats; -1 for unused.
    pub bone_indices: Vec<[f32; 4]>,
}

/// What the node type adds after the mesh header.
#[derive(Clone, Debug, PartialEq)]
pub enum MeshKind {
    TriMesh,
    Skin(Skin),
    AnimMesh(AnimMesh),
    Dangly(Dangly),
    /// A walkmesh's bounding-box tree over its faces, root first.
    Aabb(Vec<AabbNode>),
    Lightsaber(Lightsaber),
}

/// A mesh deformed by the model's bones (skin part: 100 bytes).
#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    /// Where each vertex's bone weights and bone slots sit in its MDX row.
    pub weights_offset: Option<u32>,
    pub indices_offset: Option<u32>,
    /// Per model node, the bone slot it moves, or -1, stored as floats. Indexed by the node's place in the walk from
    /// the root (a node, then each child in turn: the file's node order), which is the name index only when the name
    /// table is in that order.
    pub bone_map: Vec<f32>,
    /// Per model node, the inverse of its rest rotation and translation (the ASCII format's
    /// qbone_ref_inv and tbone_ref_inv). The rotations are four floats, unit quaternions
    /// for the nodes that are bones.
    pub qbones: Vec<Quat>,
    pub tbones: Vec<Vec3>,
    /// Per model node, the ASCII format's boneconstantindices; uninitialised values in many
    /// of the game's files.
    pub bone_constants: Vec<u32>,
    /// The model node (its place in the walk, as `bone_map`'s index) in each bone slot a vertex can name; slots past
    /// the skin's bone count hold leftovers.
    pub bones: [u16; 16],
}

/// A mesh animated by whole vertex sets sampled over time (animmesh part: 56 bytes). No
/// model in the game has one, so this follows the loader ( relocates three
/// arrays, 0x1b4 and 0x1c0) and the ASCII parser (sampleperiod, animverts
/// animtverts); the third array's meaning is a guess.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimMesh {
    pub sample_period: f32,
    pub vertex_sets: Vec<Vec3>,
    pub uv_sets: Vec<Vec3>,
    pub normal_sets: Vec<Vec3>,
}

/// Cloth and hair: vertices that swing within limits (dangly part: 28 bytes).
#[derive(Clone, Debug, PartialEq)]
pub struct Dangly {
    /// Per vertex, how free it is to move: 0 holds it still (0..180 in the game's files).
    pub constraints: Vec<f32>,
    pub displacement: f32,
    pub tightness: f32,
    pub period: f32,
    /// Per vertex, its rest position (the same as the mesh's vertices in the game's files).
    pub positions: Vec<Vec3>,
}

/// A node of an AABB tree (40 bytes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AabbNode {
    pub min: Vec3,
    pub max: Vec3,
    /// Child nodes, as indices into the tree's nodes.
    pub children: [Option<usize>; 2],
    /// The face a leaf holds, or -1.
    pub face: i32,
    /// The plane the children were split on, by the names community tools give the bits:
    /// 1, 2, 4 for +x, +y, +z and 8, 16, 32 for -x, -y, -z (0 for leaves).
    pub split_axis: u32,
}

/// A lightsaber blade (lightsaber part: 20 bytes). Its vertices are in the MDL rather than
/// the MDX, and it has no index list: PartLightsaber::Draw reads the positions
/// coordinates and normals from here and builds the blade itself, into buffers the loader
/// creates empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Lightsaber {
    pub positions: Vec<Vec3>,
    pub uvs: Vec<[f32; 2]>,
    pub normals: Vec<Vec3>,
}

/// Reads the mesh starting at `at` (just after the node header), laid out as `game`'s are.
pub(super) fn read(data: &[u8], mdx: &[u8], at: usize, flags: u16, game: Game) -> Result<Mesh> {
    let mut r = Reader::at(data, at);
    let function_pointers = [r.u32()?, r.u32()?];
    let (faces_at, face_count) = array(&mut r)?;
    let bounding_box = [vec3(&mut r)?, vec3(&mut r)?];
    let radius = r.f32()?;
    let average = vec3(&mut r)?;
    let diffuse = vec3(&mut r)?;
    let ambient = vec3(&mut r)?;
    let transparency_hint = r.u32()?;
    let textures = [fixed_string(r.take(32)?), fixed_string(r.take(32)?)];
    let _vertex_indices = array(&mut r)?; // runtime pointers (the ASCII "vertexindices")
    let _left_over_faces = array(&mut r)?;
    let (counts_at, list_count) = array(&mut r)?;
    let (offsets_at, offset_count) = array(&mut r)?;
    let _index_buffers = array(&mut r)?; // runtime: the uploaded index buffers
    let extra_at = r.usize()?;
    let extra_marker = r.u32()?;
    let extra_count = r.usize()?;
    r.take(8)?; // unknown: 3 and 0 in every file looked at
    let animate_uv = r.u32()? != 0;
    let uv_direction = [r.f32()?, r.f32()?];
    let uv_jitter = r.f32()?;
    let uv_jitter_speed = r.f32()?;
    let stride = r.u32()?;
    let mdx_flags = r.u32()?;
    let mut offset = || -> Result<Option<u32>> { Ok(Some(r.u32()?).filter(|&o| o != ABSENT)) };
    let position = offset()?;
    let normal = offset()?;
    let color = offset()?;
    let uv = [offset()?, offset()?, offset()?, offset()?];
    let tangent = [offset()?, offset()?, offset()?, offset()?];
    let layout = VertexLayout { stride, flags: mdx_flags, position, normal, color, uv, tangent };
    let vertex_count = r.u16()? as usize;
    let texture_count = r.u16()?;
    let [lightmapped, rotate_texture, background_geometry, shadow, beaming, render] = r.array::<6>()?.map(|b| b != 0);
    // The 8 bytes KOTOR II added; KOTOR I has 2 bytes of padding here.
    let (dirt_enabled, dirt_texture, dirt_coordinate_space, hide_in_holograms) = if game == Game::Kotor2 {
        let dirt_enabled = r.u8()? != 0;
        r.u8()?;
        let texture = r.u16()?;
        let space = r.u16()?;
        let hologram = r.u8()? != 0;
        r.take(3)?;
        (dirt_enabled, texture, space, hologram)
    } else {
        r.take(2)?;
        (false, 0, 0, false)
    };
    let total_area = r.f32()?;
    r.u32()?;
    let mdx_offset = r.u32()?;
    let vertices_at = r.usize()?;
    let end = r.pos();

    let mut t = table(data, "faces", faces_at, face_count, FACE_SIZE)?;
    let faces = (0..face_count)
        .map(|_| {
            Ok(Face {
                normal: vec3(&mut t)?,
                distance: t.f32()?,
                material: t.u32()?,
                adjacent: [t.u16()?, t.u16()?, t.u16()?],
                vertices: [t.u16()?, t.u16()?, t.u16()?],
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let mut t = table(data, "vertices", vertices_at, vertex_count, 12)?;
    let vertices = (0..vertex_count).map(|_| vec3(&mut t)).collect::<Result<Vec<_>>>()?;
    if list_count != offset_count {
        return Err(bad(format!("{list_count} index counts but {offset_count} index lists")));
    }
    let mut counts = table(data, "index counts", counts_at, list_count, 4)?;
    let mut offsets = table(data, "index list offsets", offsets_at, list_count, 4)?;
    let mut index_lists = (0..list_count)
        .map(|_| u16_list(data, offsets.usize()?, counts.usize()?, "index list"))
        .collect::<Result<Vec<_>>>()?;
    // An index list the engine uploads when its middle word isn't -1; -1 in
    // every game file.
    if extra_marker != ABSENT {
        index_lists.push(u16_list(data, extra_at, extra_count, "extra index list")?);
    }

    let kind = match flags & (NODE_SKIN | NODE_ANIM | NODE_DANGLY | NODE_AABB | NODE_SABER) {
        0 => MeshKind::TriMesh,
        NODE_SKIN => MeshKind::Skin(read_skin(data, end)?),
        NODE_ANIM => MeshKind::AnimMesh(read_anim(data, end)?),
        NODE_DANGLY => MeshKind::Dangly(read_dangly(data, end, vertex_count)?),
        NODE_AABB => MeshKind::Aabb(read_aabb_tree(data, Reader::at(data, end).usize()?)?),
        NODE_SABER => MeshKind::Lightsaber(read_saber(data, end, vertex_count)?),
        other => return Err(bad(format!("mesh type bits {other:#x}"))),
    };
    let skin = match &kind {
        MeshKind::Skin(skin) => Some(skin),
        _ => None,
    };
    let vertex_data = read_rows(mdx, mdx_offset as usize, vertex_count, &layout, skin)?;

    Ok(Mesh {
        function_pointers,
        faces,
        bounding_box,
        radius,
        average,
        diffuse,
        ambient,
        transparency_hint,
        textures,
        texture_count,
        index_lists,
        animate_uv,
        uv_direction,
        uv_jitter,
        uv_jitter_speed,
        lightmapped,
        rotate_texture,
        background_geometry,
        shadow,
        beaming,
        render,
        dirt_enabled,
        dirt_texture,
        dirt_coordinate_space,
        hide_in_holograms,
        total_area,
        mdx_offset,
        layout,
        vertices,
        vertex_data,
        kind,
    })
}

impl Mesh {
    /// The faces' vertex indices must be within the vertices, and the index lists should
    /// repeat the faces' corners.
    pub(super) fn check(&self, name: &str, problems: &mut Vec<String>) {
        let count = self.vertices.len();
        if let Some(i) = self.faces.iter().position(|f| f.vertices.iter().any(|&v| v as usize >= count)) {
            problems.push(format!("{name}: face {i} names a vertex past the {count} there are"));
        }
        let corners: Vec<u16> = self.faces.iter().flat_map(|f| f.vertices).collect();
        if !self.index_lists.iter().all(|list| list == &corners) {
            problems.push(format!("{name}: an index list differs from the faces' corners"));
        }
        if let Some(i) = self.index_lists.iter().flatten().position(|&v| v as usize >= count) {
            problems.push(format!("{name}: index {i} names a vertex past the {count} there are"));
        }
    }
}

fn read_skin(data: &[u8], at: usize) -> Result<Skin> {
    let mut r = Reader::at(data, at);
    let _weights = array(&mut r)?; // runtime (the ASCII "weights")
    let weights_offset = Some(r.u32()?).filter(|&o| o != ABSENT);
    let indices_offset = Some(r.u32()?).filter(|&o| o != ABSENT);
    let bone_map_at = r.usize()?;
    let bone_map_count = r.usize()?;
    let (qbones_at, qbone_count) = array(&mut r)?;
    let (tbones_at, tbone_count) = array(&mut r)?;
    let (constants_at, constant_count) = array(&mut r)?;
    let mut bones = [0; 16];
    for bone in &mut bones {
        *bone = r.u16()?;
    }
    let mut t = table(data, "bone map", bone_map_at, bone_map_count, 4)?;
    let bone_map = (0..bone_map_count).map(|_| t.f32()).collect::<Result<_>>()?;
    let mut t = table(data, "bone rotations", qbones_at, qbone_count, 16)?;
    let qbones = (0..qbone_count).map(|_| Ok([t.f32()?, t.f32()?, t.f32()?, t.f32()?])).collect::<Result<_>>()?;
    let mut t = table(data, "bone translations", tbones_at, tbone_count, 12)?;
    let tbones = (0..tbone_count).map(|_| vec3(&mut t)).collect::<Result<_>>()?;
    let mut t = table(data, "bone constants", constants_at, constant_count, 4)?;
    let bone_constants = (0..constant_count).map(|_| t.u32()).collect::<Result<_>>()?;
    Ok(Skin { weights_offset, indices_offset, bone_map, qbones, tbones, bone_constants, bones })
}

fn read_anim(data: &[u8], at: usize) -> Result<AnimMesh> {
    let mut r = Reader::at(data, at);
    let sample_period = r.f32()?;
    let mut sets = |what: &str| -> Result<Vec<Vec3>> {
        let (set_at, count) = array(&mut r)?;
        let mut t = table(data, what, set_at, count, 12)?;
        (0..count).map(|_| vec3(&mut t)).collect()
    };
    let vertex_sets = sets("animmesh vertex sets")?;
    let uv_sets = sets("animmesh uv sets")?;
    let normal_sets = sets("animmesh normal sets")?;
    Ok(AnimMesh { sample_period, vertex_sets, uv_sets, normal_sets })
}

fn read_dangly(data: &[u8], at: usize, vertex_count: usize) -> Result<Dangly> {
    let mut r = Reader::at(data, at);
    let (constraints_at, constraint_count) = array(&mut r)?;
    let displacement = r.f32()?;
    let tightness = r.f32()?;
    let period = r.f32()?;
    let positions_at = r.usize()?;
    let mut t = table(data, "dangly constraints", constraints_at, constraint_count, 4)?;
    let constraints = (0..constraint_count).map(|_| t.f32()).collect::<Result<_>>()?;
    let mut t = table(data, "dangly positions", positions_at, vertex_count, 12)?;
    let positions = (0..vertex_count).map(|_| vec3(&mut t)).collect::<Result<_>>()?;
    Ok(Dangly { constraints, displacement, tightness, period, positions })
}

/// The tree under `root`, root first, children before their siblings' subtrees. A child
/// offset of 0 is no child; a node reached twice is an error.
fn read_aabb_tree(data: &[u8], root: usize) -> Result<Vec<AabbNode>> {
    let mut nodes: Vec<AabbNode> = Vec::new();
    let mut seen = HashSet::new();
    // (offset, parent index and which child it is)
    let mut stack = vec![(root, None)];
    while let Some((at, parent)) = stack.pop() {
        if !seen.insert(at) {
            return Err(bad(format!("AABB node at {at:#x} is reached twice")));
        }
        let mut r = Reader::new(slice(data, at, AABB_NODE_SIZE, "AABB node")?);
        let min = vec3(&mut r)?;
        let max = vec3(&mut r)?;
        let children_at = [r.usize()?, r.usize()?];
        let face = r.u32()? as i32;
        let split_axis = r.u32()?;
        let index = nodes.len();
        if let Some((p, side)) = parent {
            let parent: &mut AabbNode = &mut nodes[p];
            parent.children[side] = Some(index);
        }
        nodes.push(AabbNode { min, max, children: [None, None], face, split_axis });
        for side in [1, 0] {
            if children_at[side] != 0 {
                stack.push((children_at[side], Some((index, side))));
            }
        }
    }
    Ok(nodes)
}

fn read_saber(data: &[u8], at: usize, vertex_count: usize) -> Result<Lightsaber> {
    let mut r = Reader::at(data, at);
    let positions_at = r.usize()?;
    let uvs_at = r.usize()?;
    let normals_at = r.usize()?;
    let mut t = table(data, "lightsaber positions", positions_at, vertex_count, 12)?;
    let positions = (0..vertex_count).map(|_| vec3(&mut t)).collect::<Result<_>>()?;
    let mut t = table(data, "lightsaber uvs", uvs_at, vertex_count, 8)?;
    let uvs = (0..vertex_count).map(|_| Ok([t.f32()?, t.f32()?])).collect::<Result<_>>()?;
    let mut t = table(data, "lightsaber normals", normals_at, vertex_count, 12)?;
    let normals = (0..vertex_count).map(|_| vec3(&mut t)).collect::<Result<_>>()?;
    Ok(Lightsaber { positions, uvs, normals })
}

/// The mesh's MDX rows: `count` rows of `layout.stride` bytes from `at`, with a skin's bone
/// columns.
fn read_rows(mdx: &[u8], at: usize, count: usize, layout: &VertexLayout, skin: Option<&Skin>) -> Result<VertexData> {
    let (weights, indices) = skin.map_or((None, None), |s| (s.weights_offset, s.indices_offset));
    let mut attributes = [layout.position, layout.normal, layout.color, weights, indices].into_iter().chain(layout.uv);
    if count == 0 || (attributes.all(|a| a.is_none()) && layout.tangent.iter().all(Option::is_none)) {
        return Ok(VertexData::default());
    }
    let stride = layout.stride as usize;
    if stride == 0 {
        return Err(bad("MDX rows have attributes but no size"));
    }
    let rows = slice(mdx, at, count.saturating_mul(stride), "MDX rows")?;
    let mut uvs: [Vec<[f32; 2]>; 4] = Default::default();
    let mut tangent_spaces: [Vec<[Vec3; 3]>; 4] = Default::default();
    for i in 0..4 {
        uvs[i] = column(rows, stride, layout.uv[i], "texture coordinates")?;
        tangent_spaces[i] = column::<9>(rows, stride, layout.tangent[i], "tangent space")?
            .into_iter()
            .map(|c| [[c[0], c[1], c[2]], [c[3], c[4], c[5]], [c[6], c[7], c[8]]])
            .collect();
    }
    Ok(VertexData {
        positions: column(rows, stride, layout.position, "positions")?,
        normals: column(rows, stride, layout.normal, "normals")?,
        colors: column(rows, stride, layout.color, "colours")?,
        uvs,
        tangent_spaces,
        bone_weights: column(rows, stride, weights, "bone weights")?,
        bone_indices: column(rows, stride, indices, "bone indices")?,
    })
}

/// An attribute of `N` floats at byte `offset` of every row, or nothing if the mesh lacks it.
fn column<const N: usize>(rows: &[u8], stride: usize, offset: Option<u32>, what: &str) -> Result<Vec<[f32; N]>> {
    let Some(offset) = offset else { return Ok(Vec::new()) };
    let offset = offset as usize;
    if offset.checked_add(4 * N).is_none_or(|end| end > stride) {
        return Err(bad(format!("MDX {what} at {offset} runs past the {stride}-byte row")));
    }
    rows.chunks_exact(stride)
        .map(|row| {
            let mut r = Reader::at(row, offset);
            let mut value = [0.0; N];
            for v in &mut value {
                *v = r.f32()?;
            }
            Ok(value)
        })
        .collect()
}

/// `count` u16s at `at`.
fn u16_list(data: &[u8], at: usize, count: usize, what: &str) -> Result<Vec<u16>> {
    let mut t = table(data, what, at, count, 2)?;
    (0..count).map(|_| t.u16()).collect()
}
