//! - : the lightmap's texture indices, the per-corner smoothed normals (the summed
//! face normals of the faces that share the corner's position and a smoothing group), the
//! bounding box, the average point and the radius
//! - : one vertex per distinct corner (position, four
//! texture coordinates, normal, colour, and for dangly meshes the constraint), the faces' vertex
//! indices, and (but for AABB meshes) the faces whose corners repeat a vertex dropped
//! - : each face's plane and the face across each edge
//! - : the index list (the faces' corners)
//! - the MDX layout and rows, the end row (1e7), the vertex positions
//! - : the total area (trimeshes and AABB meshes)
//! - for lightsabers:, the corner build, then the blade's 176 vertices
//! from the corners the vertex colours mark (`finish_saber`).

// Index loops over the game's parallel arrays read as the game's do.
#![allow(clippy::needless_range_loop)]

use super::ascii::{AsciiMesh, AsciiNode, Reader};
use super::ascii_scan::{magnitude, r, w};
use super::*;
use super::mesh::{MDX_NORMAL, MDX_POSITION, MDX_UV};

/// What the mesh build produced.
#[derive(Clone, Debug, Default)]
pub struct Built {
    pub faces: Vec<Face>,
    /// The vertex records' positions, normals and four texture-coordinate sets.
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: [Vec<[f32; 2]>; 4],
    pub layout: VertexLayout,
    pub mdx_offset: u32,
    pub texture_count: u16,
    pub index_lists: Vec<Vec<u16>>,
    pub total_area: f32,
    /// Dangly meshes: the constraints, one per vertex.
    pub constraints: Option<Vec<f32>>,
}

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [r(w(a[0]) - w(b[0])), r(w(a[1]) - w(b[1])), r(w(a[2]) - w(b[2]))]
}

/// operator*: the sum `b + a`.
fn add(a: V3, b: V3) -> V3 {
    [r(w(b[0]) + w(a[0])), r(w(b[1]) + w(a[1])), r(w(b[2]) + w(a[2]))]
}

fn scale(s: f32, v: V3) -> V3 {
    [r(w(s) * w(v[0])), r(w(s) * w(v[1])), r(w(s) * w(v[2]))]
}

/// dotProd, stored as a float.
fn dot(a: V3, b: V3) -> f32 {
    r((w(a[0]) * w(b[0]) + w(a[1]) * w(b[1])) + w(a[2]) * w(b[2]))
}

/// The inline cross product of, and : (p.z q.y - p.y q.z
/// p.x q.z - p.z q.x, p.y q.x - p.x q.y), each part from two products in doubles.
fn cross(p: V3, q: V3) -> V3 {
    [
        r(w(p[2]) * w(q[1]) - w(p[1]) * w(q[2])),
        r(w(p[0]) * w(q[2]) - w(p[2]) * w(q[0])),
        r(w(p[1]) * w(q[0]) - w(p[0]) * w(q[1])),
    ]
}

/// Vector::Normalize: times `1 / |v|` (a float) from 1e-9 up, else (1, 0, 0).
fn normalize(v: V3) -> V3 {
    let m = magnitude(v);
    if m >= 1e-9 { scale(r(1.0 / w(m)), v) } else { [1.0, 0.0, 0.0] }
}

/// : the unit normal of the triangle a b c.
fn triangle_normal(a: V3, b: V3, c: V3) -> V3 {
    let n = cross(sub(c, b), sub(b, a));
    let m = magnitude(n);
    if m == 0.0 { [1.0, 0.0, 0.0] } else { scale(r(1.0 / w(m)), n) }
}

/// `__ftol`: truncation toward zero.
fn ftol(v: f32) -> i32 {
    ftol_double(f64::from(v))
}

/// `__ftol` of an x87 value held at 53 bits.
fn ftol_double(v: f64) -> i32 {
    if v.is_nan() || v >= 2_147_483_648.0 || v < -2_147_483_648.0 { i32::MIN } else { v as i32 }
}

fn at<T: Copy>(list: &[T], index: i32, what: &str) -> Result<T> {
    usize::try_from(index)
        .ok()
        .and_then(|i| list.get(i).copied())
        .ok_or_else(|| bad(format!("ASCII mesh: {what} index {index} past the {} there are", list.len())))
}

/// for one node.
pub(super) fn finish(reader: &mut Reader, node: &mut AsciiNode) -> Result<()> {
    match node.flags {
        // : an emitter raises the model's radius to 40.
        0x5 => {
            if !reader.geometry.animation && reader.radius < 40.0 {
                reader.radius = 40.0;
            }
        }
        0x21 | 0x221 | 0x121 | 0x61 => {
            let mesh = node.mesh.as_mut().expect("mesh node");
            let flags = node.flags;
            finish_mesh(reader, flags, mesh)?;
        }
        0x821 => {
            let mesh = node.mesh.as_mut().expect("mesh node");
            finish_saber(reader, mesh)?;
        }
        _ => {}
    }
    Ok(())
}

fn finish_mesh(reader: &mut Reader, flags: u16, mesh: &mut AsciiMesh) -> Result<()> {
    let trimesh = flags == 0x21 || flags == 0x221;
    if trimesh {
        if mesh.texture0.is_empty() {
            mesh.texture0 = b"NULL".to_vec();
        }
        if mesh.texture1.len() > 0x10 {
            mesh.texture1.truncate(0x10);
        }
    }
    let normals = smooth(reader, mesh)?;
    if flags == 0x61 {
        // : the skin's build runs later.
        reader.texindices = Default::default();
        mesh.built = Some(Built { faces: binary_faces(mesh), layout: unbuilt_layout(), ..Default::default() });
        return Ok(());
    }
    let mut built = Built { faces: binary_faces(mesh), layout: unbuilt_layout(), ..Default::default() };
    if !mesh.faces.is_empty() {
        let records = if flags == 0x121 { build_dangly(mesh, &normals, &mut built)? } else { build(mesh, &normals, &mut built, flags == 0x221)? };
        planes(mesh, &mut built)?;
        let corners: Vec<i32> = built.faces.iter().flat_map(|f| f.vertices).map(i32::from).collect();
        let mut counts = mesh.index_counts.clone();
        counts.push(corners.len() as i32);
        let lists = mesh.index_lists.iter().chain(std::iter::once(&corners));
        built.index_lists = lists
            .enumerate()
            .map(|(k, list)| {
                let n = *counts.get(k).ok_or_else(|| bad(format!("ASCII mesh: index list {k} has no vertexindicescount")))?;
                let entries = usize::try_from(n).ok().and_then(|n| list.get(..n));
                let entries = entries.ok_or_else(|| bad(format!("ASCII mesh: vertexindicescount {n} for an index list of {}", list.len())))?;
                Ok(entries.iter().map(|&i| i as u16).collect())
            })
            .collect::<Result<_>>()?;
        layout(reader, &records, &mut built);
    }
    if trimesh {
        built.total_area = total_area(&built);
    }
    reader.texindices = Default::default();
    mesh.built = Some(built);
    Ok(())
}

const SABER_REPEATS: usize = 20;
const SABER_MARKS: usize = 8;
const SABER_STRIP: usize = 4;
/// The lightsaber's vertex count, (20 + 20) * 4 + 8 * 2.
pub(super) const SABER_VERTICES: usize = 2 * (SABER_MARKS + SABER_REPEATS * SABER_STRIP);

/// The corner a lightsaber vertex's colour part marks: `ftol(part * 255.0 + 0.5)`, the product
/// and sum in doubles.
pub(super) fn saber_mark(part: f32) -> i32 {
    ftol_double(f64::from(part) * 255.0 + 0.5)
}

/// Where no vertex marks a corner the engine reads on past the colour list until something does or
/// it faults; the Rust stops with an error.
fn finish_saber(reader: &mut Reader, mesh: &mut AsciiMesh) -> Result<()> {
    let normals = smooth(reader, mesh)?;
    let mut built = Built { faces: binary_faces(mesh), ..Default::default() };
    build(mesh, &normals, &mut built, false)?;
    built.index_lists = mesh.index_lists.iter().map(|l| l.iter().map(|&i| i as u16).collect()).collect();
    built.layout = VertexLayout::default();
    // : the constructor's 0, plus one.
    built.texture_count = 1;
    built.positions.reserve(SABER_VERTICES);
    built.normals.reserve(SABER_VERTICES);
    built.uvs[0].reserve(SABER_VERTICES);
    for part in [0, 2] {
        let mut strip = [0usize; SABER_STRIP];
        for c in 0..SABER_MARKS {
            let j = mesh
                .colors
                .iter()
                .position(|colour| saber_mark(colour[part]) == c as i32)
                .ok_or_else(|| bad(format!("ASCII lightsaber: no vertex colour marks corner {c}")))?;
            if c < SABER_STRIP {
                strip[c] = built.positions.len();
            }
            let uv = at(&mesh.tverts[0], j as i32, "texture vertex")?;
            built.uvs[0].push([uv[0], uv[1]]);
            built.normals.push(at(&normals, j as i32, "normal")?);
            built.positions.push(at(&mesh.verts, j as i32, "vertex")?);
        }
        for _ in 0..SABER_REPEATS {
            for &k in &strip {
                built.uvs[0].push(built.uvs[0][k]);
                built.normals.push(built.normals[k]);
                built.positions.push(built.positions[k]);
            }
        }
    }
    mesh.built = Some(built);
    Ok(())
}

fn unbuilt_layout() -> VertexLayout {
    VertexLayout { stride: u32::MAX, ..Default::default() }
}

/// The binary faces as the parse leaves them.
fn binary_faces(mesh: &AsciiMesh) -> Vec<Face> {
    mesh.faces
        .iter()
        .map(|f| Face { normal: [0.0; 3], distance: 0.0, material: f.material as u32, adjacent: [0; 3], vertices: [0; 3] })
        .collect()
}

/// : texture indices, smoothed normals, bounds, average, radius. Returns the normals.
fn smooth(reader: &mut Reader, mesh: &mut AsciiMesh) -> Result<Vec<V3>> {
    if reader.texindices[0].is_empty() && mesh.lightmapped {
        for f in &mesh.faces {
            reader.texindices[0].push([f.tv[0] as f32, f.tv[1] as f32, f.tv[2] as f32]);
        }
    }
    // Faces by position index, in face order: the only faces the corner loop can match.
    let mut by_vertex: std::collections::HashMap<i32, Vec<usize>> = std::collections::HashMap::new();
    for (j, f) in mesh.faces.iter().enumerate() {
        for &v in &f.v {
            let list = by_vertex.entry(v).or_default();
            if list.last() != Some(&j) {
                list.push(j);
            }
        }
    }
    let mut normals: Vec<V3> = Vec::new();
    for i in 0..mesh.faces.len() {
        let group = mesh.faces[i].group;
        for k in 0..3 {
            for (set, list) in reader.texindices.iter().enumerate() {
                if !list.is_empty() {
                    // Past the list the engine reads whatever follows it (0 here).
                    let t = list.get(i).copied().unwrap_or([0.0; 3]);
                    for c in 0..3 {
                        mesh.faces[i].tv[3 * (set + 1) + c] = ftol(t[c]);
                    }
                }
            }
            mesh.faces[i].normal[k] = -1;
            let vertex = mesh.faces[i].v[k];
            let mut sum = [0.0f32; 3];
            for &j in by_vertex.get(&vertex).map(Vec::as_slice).unwrap_or(&[]) {
                let fj = mesh.faces[j];
                // : the last corner holding the position.
                let Some(l) = (0..3).rev().find(|&l| fj.v[l] == vertex) else { continue };
                if j != i && fj.group & group == 0 {
                    continue;
                }
                let p0 = at(&mesh.verts, fj.v[0], "vertex")?;
                let p1 = at(&mesh.verts, fj.v[1], "vertex")?;
                let p2 = at(&mesh.verts, fj.v[2], "vertex")?;
                let n = cross(sub(p2, p1), sub(p1, p0));
                sum = add(sum, n);
                if j < i && fj.group == group {
                    mesh.faces[i].normal[k] = fj.normal[l];
                    break;
                }
            }
            if magnitude(sum) != 0.0 {
                sum = normalize(sum);
            }
            if mesh.faces[i].normal[k] == -1 {
                mesh.faces[i].normal[k] = normals.len() as i32;
                normals.push(sum);
            }
        }
    }
    let mut total = [0.0f32; 3];
    for v in &mesh.verts {
        for c in 0..3 {
            mesh.bmin[c] = if v[c] <= mesh.bmin[c] { v[c] } else { mesh.bmin[c] };
            mesh.bmax[c] = if mesh.bmax[c] <= v[c] { v[c] } else { mesh.bmax[c] };
        }
        total = [r(w(total[0]) + w(v[0])), r(w(total[1]) + w(v[1])), r(w(total[2]) + w(v[2]))];
    }
    let n = mesh.verts.len() as f32;
    mesh.average = if n == 0.0 { total } else { scale(r(1.0 / w(n)), total) };
    for v in &mesh.verts {
        let m = magnitude(sub(*v, mesh.average));
        if mesh.radius < m {
            mesh.radius = m;
        }
    }
    Ok(normals)
}

#[derive(Clone, Copy)]
struct Record {
    position: V3,
    uv: [V3; 4],
    normal: V3,
    color: V3,
    /// Bits 1, 2, 4, 8: which texture sets the record has.
    sets: u8,
    constraint: f32,
}

impl Record {
    /// / comparison as a hash key: the floats' bits with -0 as 0; a
    /// record with a NaN equals nothing (None).
    fn key(&self, dangly: bool) -> Option<Vec<u32>> {
        let mut key = Vec::with_capacity(22);
        let floats = self.position.iter().chain(self.uv.iter().flatten()).chain(&self.normal).chain(&self.color);
        let constraint = dangly.then_some(&self.constraint);
        for &f in floats.chain(constraint) {
            if f.is_nan() {
                return None;
            }
            key.push(if f == 0.0 { 0 } else { f.to_bits() });
        }
        Some(key)
    }
}

fn record(mesh: &AsciiMesh, normals: &[V3], face: &super::ascii_scan::AsciiFace, k: usize, color: bool) -> Result<Record> {
    let mut uv = [[0.0f32; 3]; 4];
    let mut sets = 0;
    for (set, slot) in uv.iter_mut().enumerate() {
        if !mesh.tverts[set].is_empty() {
            *slot = at(&mesh.tverts[set], face.tv[3 * set + k], "texture vertex")?;
            sets |= 1 << set;
        }
    }
    Ok(Record {
        position: at(&mesh.verts, face.v[k], "vertex")?,
        uv,
        normal: at(normals, face.normal[k], "normal")?,
        color: if color && !mesh.colors.is_empty() { at(&mesh.colors, face.v[k], "colour")? } else { [1.0; 3] },
        sets,
        constraint: 0.0,
    })
}

/// : the distinct corners, the faces' vertex indices, the degenerate faces dropped.
fn build(mesh: &AsciiMesh, normals: &[V3], built: &mut Built, aabb: bool) -> Result<Vec<Record>> {
    let mut records: Vec<Record> = Vec::new();
    let mut seen: std::collections::HashMap<Vec<u32>, u16> = std::collections::HashMap::new();
    for (i, face) in mesh.faces.iter().enumerate() {
        for k in 0..3 {
            let rec = record(mesh, normals, face, k, true)?;
            let key = rec.key(false);
            let index = match key.as_ref().and_then(|k| seen.get(k)) {
                Some(&index) => index,
                None => {
                    let index = records.len() as u16;
                    if let Some(key) = key {
                        seen.insert(key, index);
                    }
                    records.push(rec);
                    index
                }
            };
            built.faces[i].vertices[k] = index;
        }
    }
    if !aabb {
        for i in (0..built.faces.len()).rev() {
            let v = built.faces[i].vertices;
            if v[0] == v[1] || v[0] == v[2] || v[1] == v[2] {
                built.faces.remove(i);
            }
        }
    }
    Ok(records)
}

/// : the dangly build, each vertex with its position's constraint (no faces dropped).
fn build_dangly(mesh: &AsciiMesh, normals: &[V3], built: &mut Built) -> Result<Vec<Record>> {
    let mut records: Vec<Record> = Vec::new();
    let mut constraints = Vec::new();
    let mut seen: std::collections::HashMap<Vec<u32>, u16> = std::collections::HashMap::new();
    for (i, face) in mesh.faces.iter().enumerate() {
        for k in 0..3 {
            let mut rec = record(mesh, normals, face, k, false)?;
            rec.constraint = at(&mesh.constraints, face.v[k], "constraint")?;
            let key = rec.key(true);
            let index = match key.as_ref().and_then(|k| seen.get(k)) {
                Some(&index) => index,
                None => {
                    let index = records.len() as u16;
                    if let Some(key) = key {
                        seen.insert(key, index);
                    }
                    records.push(rec);
                    constraints.push(rec.constraint);
                    index
                }
            };
            built.faces[i].vertices[k] = index;
        }
    }
    built.constraints = Some(constraints);
    Ok(records)
}

/// : each binary face's plane, from the parsed face of the same index (the two lists
/// part once degenerate faces are dropped, as in the engine), and the face across each edge.
fn planes(mesh: &AsciiMesh, built: &mut Built) -> Result<()> {
    let count = built.faces.len();
    let mut by_vertex: std::collections::HashMap<i32, Vec<usize>> = std::collections::HashMap::new();
    for (c, f) in mesh.faces.iter().enumerate().take(count) {
        for &v in &f.v {
            let list = by_vertex.entry(v).or_default();
            if list.last() != Some(&c) {
                list.push(c);
            }
        }
    }
    for i in 0..count {
        let t = mesh.faces[i];
        let a = at(&mesh.verts, t.v[0], "vertex")?;
        let b = at(&mesh.verts, t.v[1], "vertex")?;
        let c = at(&mesh.verts, t.v[2], "vertex")?;
        let normal = triangle_normal(a, b, c);
        built.faces[i].normal = normal;
        built.faces[i].distance = -dot(normal, a);
        for k in 0..3 {
            let (from, to) = (t.v[k], t.v[(k + 1) % 3]);
            let mut adjacent = 0xffff;
            for &other in by_vertex.get(&from).map(Vec::as_slice).unwrap_or(&[]) {
                if other == i {
                    continue;
                }
                let o = mesh.faces[other].v;
                let hit = (0..3).any(|l| o[l] == from && (o[(l + 1) % 3] == to || o[(l + 2) % 3] == to));
                if hit {
                    adjacent = other as u16;
                    break;
                }
            }
            built.faces[i].adjacent[k] = adjacent;
        }
    }
    Ok(())
}

/// The MDX layout and rows: position at 0, normal at 12, then each
/// texture set the first vertex has; the mesh's rows start at the model's extent plus the
/// extent's remainder by 16, and take one row more than the vertices (the end row).
fn layout(reader: &mut Reader, records: &[Record], built: &mut Built) {
    let sets = records.first().map_or(0, |r| r.sets);
    let mut layout = VertexLayout {
        stride: 0x18,
        flags: MDX_POSITION | MDX_NORMAL,
        position: Some(0),
        normal: Some(0xc),
        ..unbuilt_layout()
    };
    let mut texture_count = 0;
    for set in 0..4 {
        if sets & (1 << set) != 0 {
            layout.flags |= MDX_UV[set];
            layout.uv[set] = Some(layout.stride);
            layout.stride += 8;
            texture_count += 1;
        }
    }
    let remainder = reader.mdx_used % 16;
    built.mdx_offset = reader.mdx_used + remainder;
    reader.mdx_used += (records.len() as u32 + 1) * layout.stride + remainder;
    built.layout = layout;
    built.texture_count = texture_count;
    built.positions = records.iter().map(|r| r.position).collect();
    built.normals = records.iter().map(|r| r.normal).collect();
    for set in 0..4 {
        if sets & (1 << set) != 0 {
            built.uvs[set] = records.iter().map(|r| [r.uv[set][0], r.uv[set][1]]).collect();
        }
    }
}

/// : half the cross product's length of each face, summed as floats.
fn total_area(built: &Built) -> f32 {
    let mut area = 0.0f32;
    for f in &built.faces {
        let Some(a) = built.positions.get(f.vertices[0] as usize) else { continue };
        let (Some(b), Some(c)) = (built.positions.get(f.vertices[1] as usize), built.positions.get(f.vertices[2] as usize)) else {
            continue;
        };
        let n = cross(sub(*b, *a), sub(*c, *a));
        let half = r(w(magnitude(n)) / 2.0);
        area = r(w(area) + w(half));
    }
    area
}

/// The AABB tree root first, each node's first child's subtree before its second's.
fn flatten(root: &super::ascii::AsciiAabb) -> Vec<AabbNode> {
    let mut out: Vec<AabbNode> = Vec::new();
    let mut stack: Vec<(&super::ascii::AsciiAabb, Option<(usize, usize)>)> = vec![(root, None)];
    while let Some((node, parent)) = stack.pop() {
        let index = out.len();
        if let Some((p, side)) = parent {
            out[p].children[side] = Some(index);
        }
        out.push(AabbNode { min: node.min, max: node.max, children: [None, None], face: node.face, split_axis: node.split });
        for side in [1, 0] {
            if let Some(child) = &node.children[side] {
                stack.push((child, Some((index, side))));
            }
        }
    }
    out
}

/// A parsed mesh node as the binary reader's `Mesh`.
pub(super) fn to_mesh(flags: u16, mesh: &AsciiMesh) -> Mesh {
    let built = mesh.built.clone().unwrap_or_else(|| Built { faces: binary_faces(mesh), layout: unbuilt_layout(), ..Default::default() });
    let text = |b: &[u8]| crate::text::decode(b);
    let kind = match flags & (NODE_SKIN | NODE_ANIM | NODE_DANGLY | NODE_AABB | NODE_SABER) {
        NODE_SKIN => MeshKind::Skin(Skin {
            weights_offset: None,
            indices_offset: None,
            bone_map: Vec::new(),
            qbones: mesh.qbones.clone(),
            tbones: mesh.tbones.clone(),
            bone_constants: mesh.bone_constants.iter().map(|&c| c as u32).collect(),
            bones: [0; 16],
        }),
        NODE_ANIM => MeshKind::AnimMesh(AnimMesh {
            sample_period: mesh.sample_period,
            vertex_sets: mesh.anim_verts.clone(),
            uv_sets: mesh.anim_tverts.clone(),
            normal_sets: Vec::new(),
        }),
        NODE_DANGLY => MeshKind::Dangly(Dangly {
            constraints: built.constraints.clone().unwrap_or_else(|| mesh.constraints.clone()),
            displacement: mesh.displacement,
            tightness: mesh.tightness,
            period: mesh.period,
            positions: built.positions.clone(),
        }),
        NODE_AABB => MeshKind::Aabb(mesh.aabb.as_ref().map(flatten).unwrap_or_default()),
        NODE_SABER => MeshKind::Lightsaber(Lightsaber {
            positions: built.positions.clone(),
            uvs: built.uvs[0].clone(),
            normals: built.normals.clone(),
        }),
        _ => MeshKind::TriMesh,
    };
    // A lightsaber's vertices are in its part, as the binary reader gives them.
    let saber = flags & NODE_SABER != 0;
    let data = if saber { Built::default() } else { built.clone() };
    Mesh {
        function_pointers: Game::Kotor2.mesh_pointers(flags).unwrap_or([0, 0]),
        faces: built.faces.clone(),
        bounding_box: [mesh.bmin, mesh.bmax],
        radius: mesh.radius,
        average: mesh.average,
        diffuse: mesh.diffuse,
        ambient: mesh.ambient,
        transparency_hint: mesh.transparency_hint as u32,
        textures: [text(&mesh.texture0), text(&mesh.texture1)],
        texture_count: built.texture_count,
        index_lists: built.index_lists.clone(),
        animate_uv: mesh.animate_uv != 0,
        uv_direction: mesh.uv_direction,
        uv_jitter: mesh.uv_jitter,
        uv_jitter_speed: mesh.uv_jitter_speed,
        lightmapped: mesh.lightmapped,
        rotate_texture: mesh.rotate_texture,
        background_geometry: mesh.background,
        shadow: mesh.shadow,
        beaming: mesh.beaming,
        render: mesh.render,
        dirt_enabled: mesh.dirt_enabled,
        dirt_texture: mesh.dirt_texture,
        dirt_coordinate_space: mesh.dirt_worldspace,
        hide_in_holograms: mesh.hologram,
        total_area: built.total_area,
        mdx_offset: built.mdx_offset,
        layout: built.layout,
        vertices: built.positions.clone(),
        vertex_data: VertexData {
            positions: data.positions,
            normals: data.normals,
            colors: Vec::new(),
            uvs: data.uvs,
            tangent_spaces: Default::default(),
            bone_weights: Vec::new(),
            bone_indices: Vec::new(),
        },
        kind,
    }
}
