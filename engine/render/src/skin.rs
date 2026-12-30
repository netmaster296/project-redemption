//! - [`cpu_skin`] is the loops of : each vertex of the draw lists turned by up to four
//! bones (`position * matrix + bone position`, times its weight, summed in f32 steps).
//! - [`post_process_slots`] is the bone-slot assignment in PartSkin::PostProcess and
//! the layout of the vertex pool it builds (offsets and the last vertex).

pub type V3 = [f32; 3];
/// (w, x, y, z).
pub type Q = [f32; 4];
/// matrix: rows x, y, z axes of an orientation, nine floats.
pub type M3 = [f32; 9];

/// 1 in the image: a quaternion with w = 1 or -1 turns nothing.
pub const UNIT_SHORTCUT: bool = true;

fn d(x: f32) -> f64 {
    f64::from(x)
}

pub fn rotate(q: Q, v: V3) -> V3 {
    if q[0].abs() == 1.0 && UNIT_SHORTCUT {
        return v;
    }
    let [w, x, y, z] = q;
    let (xx, yy, zz) = (x * x, y * y, z * z);
    let (xy, xz, xw) = (x * y, x * z, x * w);
    let (yz, yw, zw) = (y * z, y * w, z * w);
    let two = 2.0;
    let ox = d(v[0]) * (1.0 - (d(zz) + d(yy)) * two) + d(v[1]) * ((d(xy) - d(zw)) * two) + d(v[2]) * ((d(yw) + d(xz)) * two);
    let oy = d(v[0]) * ((d(zw) + d(xy)) * two) + d(v[1]) * (1.0 - (d(zz) + d(xx)) * two) + d(v[2]) * ((d(yz) - d(xw)) * two);
    let oz = d(v[0]) * ((d(xz) - d(yw)) * two) + d(v[1]) * ((d(xw) + d(yz)) * two) + d(v[2]) * (1.0 - (d(yy) + d(xx)) * two);
    [ox as f32, oy as f32, oz as f32]
}

/// the game's quaternion product as and RenderSkinned write it: `a` is the node's (or
/// the qbone), `b` what it is multiplied into. The sums keep the game's grouping.
pub fn qmul(a: Q, b: Q) -> Q {
    let w = ((d(a[0]) * d(b[0]) - d(a[1]) * d(b[1])) - d(a[2]) * d(b[2])) - d(a[3]) * d(b[3]);
    let x = (d(a[3]) * d(b[2]) + (d(a[0]) * d(b[1]) + d(a[1]) * d(b[0]))) - d(a[2]) * d(b[3]);
    let y = d(a[1]) * d(b[3]) + (d(a[0]) * d(b[2]) + (d(a[2]) * d(b[0]) - d(a[3]) * d(b[1])));
    let z = d(a[0]) * d(b[3]) + ((d(a[2]) * d(b[1]) + d(a[3]) * d(b[0])) - d(a[1]) * d(b[2]));
    [w as f32, x as f32, y as f32, z as f32]
}

pub fn axes(q: Q) -> M3 {
    let [w, x, y, z] = q.map(d);
    let two = 2.0;
    let x_axis = [(1.0 - (z * z + y * y) * two) as f32, ((z * w + y * x) * two) as f32, ((z * x - y * w) * two) as f32];
    // Quaternion::ydir.
    let y_axis = [((y * x - z * w) * two) as f32, (1.0 - (z * z + x * x) * two) as f32, ((x * w + z * y) * two) as f32];
    // Quaternion::zdir.
    let z_axis = [((y * w + z * x) * two) as f32, ((z * y - x * w) * two) as f32, (1.0 - (y * y + x * x) * two) as f32];
    [x_axis[0], x_axis[1], x_axis[2], y_axis[0], y_axis[1], y_axis[2], z_axis[0], z_axis[1], z_axis[2]]
}

pub fn mat_apply(m: &M3, v: V3) -> V3 {
    let c = |i: usize| ((d(v[0]) * d(m[i]) + d(v[1]) * d(m[i + 3])) + d(v[2]) * d(m[i + 6])) as f32;
    [c(0), c(1), c(2)]
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// One node of the model's part tree as the engine reads it: position (+8), orientation (w
/// first) and the tree.
#[derive(Clone, Debug)]
pub struct Part {
    pub position: V3,
    pub orientation: Q,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Bones {
    pub tbone: Vec<V3>,
    pub qbone: Vec<Q>,
}

/// What RenderSkinned hands : a position and a matrix per node in the game's order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoneFrames {
    pub positions: Vec<V3>,
    pub matrices: Vec<M3>,
    /// The orientation each matrix came from (qbone times the node's, as stored in the list
    /// RenderSkinned overwrites).
    pub orientations: Vec<Q>,
}

/// The node's accumulated frame after one more level: two blocks.
fn descend(node: &Part, pos: V3, q: Q) -> (V3, Q) {
    let rotated = rotate(q, node.position);
    (add(pos, rotated), qmul(node.orientation, q))
}

/// The depth-first order lists the nodes in (a node, then each child in turn).
pub fn depth_first(parts: &[Part], root: usize) -> Vec<usize> {
    let mut order = Vec::with_capacity(parts.len());
    let mut stack = vec![root];
    while let Some(i) = stack.pop() {
        order.push(i);
        for &c in parts[i].children.iter().rev() {
            stack.push(c);
        }
    }
    order
}

/// The root of the tree `part` hangs in.
pub fn root_of(parts: &[Part], mut part: usize) -> usize {
    while let Some(p) = parts[part].parent {
        part = p;
    }
    part
}

/// The inverse of a part's transform up to the root, as RenderSkinned's first stage builds it:
/// a position and an orientation (w negated) that carry the model's space into the part's.
pub fn inverse_chain(parts: &[Part], part: usize) -> (V3, Q) {
    let o = parts[part].orientation;
    let mut q = [-o[0], o[1], o[2], o[3]];
    let p = parts[part].position;
    let mut pos = rotate(q, [-p[0], -p[1], -p[2]]);
    let mut cur = part;
    while let Some(parent) = parts[cur].parent {
        cur = parent;
        let o = parts[cur].orientation;
        let qp = [-o[0], o[1], o[2], o[3]];
        let pp = parts[cur].position;
        let turned = rotate(qp, [-pp[0], -pp[1], -pp[2]]);
        pos = add(rotate(q, turned), pos);
        q = qmul(qp, q);
    }
    (pos, q)
}

/// RenderSkinned's bone stage for the skin at `part`: the inverse chain, the walk down the tree
/// from the root, and each node's final position and matrix. `bones` are indexed by the walk's
/// order (the nodes of `depth_first`); a node without one keeps zeros (the engine reads past the
/// arrays there).
pub fn bone_frames(parts: &[Part], part: usize, bones: &Bones) -> BoneFrames {
    let (pos, q) = inverse_chain(parts, part);
    let root = root_of(parts, part);
    // : each node's accumulated position and orientation, pushed before its children.
    let mut walk: Vec<(V3, Q)> = Vec::with_capacity(parts.len());
    fn go(parts: &[Part], node: usize, pos: V3, q: Q, out: &mut Vec<(V3, Q)>) {
        let (p, nq) = descend(&parts[node], pos, q);
        out.push((p, nq));
        for &c in &parts[node].children {
            go(parts, c, p, nq, out);
        }
    }
    go(parts, root, pos, q, &mut walk);
    let mut frames = BoneFrames::default();
    for (i, &(p, q)) in walk.iter().enumerate() {
        let t = bones.tbone.get(i).copied().unwrap_or([0.0; 3]);
        let qb = bones.qbone.get(i).copied().unwrap_or([0.0; 4]);
        let turned = rotate(q, t);
        frames.positions.push(add(turned, p));
        let nq = qmul(qb, q);
        frames.orientations.push(nq);
        frames.matrices.push(axes(nq));
    }
    frames
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub position: V3,
    pub normal: V3,
    pub weights: [f32; 4],
    pub slots: [f32; 4],
}

/// output pools (12 bytes a vertex each).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skinned {
    pub positions: Vec<V3>,
    pub normals: Vec<V3>,
}

/// A vertex turned by its bones: inner loop. `lookup` maps a slot to the node
/// a slot outside the table adds nothing.
fn skin_vertex(row: &Row, table: &[i16], frames: &BoneFrames, slot_of: impl Fn(usize) -> Option<usize>) -> (V3, V3, bool) {
    let mut p = [0.0f32; 3];
    let mut n = [0.0f32; 3];
    let mut folded = false;
    for k in 0..4 {
        let w = row.weights[k];
        if w == 0.0 {
            continue;
        }
        let Some(slot) = slot_of(k) else { continue };
        let Some(&node) = table.get(slot) else { continue };
        let Ok(node) = usize::try_from(node) else { continue };
        let (Some(pos), Some(m)) = (frames.positions.get(node), frames.matrices.get(node)) else { continue };
        let turned = mat_apply(m, row.position);
        let s = add(turned, *pos);
        for i in 0..3 {
            let c = w * s[i];
            p[i] += c;
        }
        let tn = mat_apply(m, row.normal);
        for i in 0..3 {
            let c = w * tn[i];
            n[i] += c;
        }
        folded = true;
    }
    (p, n, folded)
}

pub fn cpu_skin(rows: &[Row], table: &[i16], frames: &BoneFrames, lists: &[Vec<u16>], extra: &[u16], shell: Option<f32>, out: &mut Skinned) {
    let n_rows = rows.len();
    if out.positions.len() < n_rows {
        out.positions.resize(n_rows, [0.0; 3]);
        out.normals.resize(n_rows, [0.0; 3]);
    }
    for list in lists {
        for &i in list {
            let Some(row) = rows.get(i as usize) else { continue };
            let (p, n, folded) = skin_vertex(row, table, frames, |k| (row.slots[k] >= 0.0).then_some(row.slots[k] as i64 as usize));
            // Preserve rest-pose geometry when a vertex has zero/unmapped bone weights (e.g.
            // retail `n_jedirobef.mdl` torso/arms 0-bone skin meshes) instead of collapsing to (0,0,0).
            if folded {
                out.positions[i as usize] = p;
                out.normals[i as usize] = n;
            } else {
                out.positions[i as usize] = row.position;
                out.normals[i as usize] = row.normal;
            }
        }
    }
    for &i in extra {
        let Some(row) = rows.get(i as usize) else { continue };
        // The words of the slot floats, little endian: word k is half k / 2 of float 0.
        let words: Vec<u16> = row.slots.iter().flat_map(|s| [(s.to_bits() & 0xffff) as u16, (s.to_bits() >> 16) as u16]).collect();
        let mut acc_p = [0.0f32; 3];
        let mut acc_n = [0.0f32; 3];
        let mut folded = false;
        for (&w, &word) in row.weights.iter().zip(&words) {
            if w == 0.0 {
                continue;
            }
            let Some(&node) = table.get(word as usize) else { continue };
            let Ok(node) = usize::try_from(node) else { continue };
            let (Some(pos), Some(m)) = (frames.positions.get(node), frames.matrices.get(node)) else { continue };
            let s = add(mat_apply(m, row.position), *pos);
            for (a, v) in acc_p.iter_mut().zip(s) {
                let c = w * v;
                *a += c;
            }
            let tn = mat_apply(m, row.normal);
            for (a, v) in acc_n.iter_mut().zip(tn) {
                let c = w * v;
                *a += c;
            }
            folded = true;
        }
        if !folded {
            acc_p = row.position;
            acc_n = row.normal;
        }
        if let Some(bump) = shell {
            // The product is stored as a float, then added.
            for (p, n) in acc_p.iter_mut().zip(acc_n) {
                let c = bump * n;
                *p += c;
            }
        }
        out.positions[i as usize] = acc_p;
        out.normals[i as usize] = acc_n;
    }
}

// PartSkin::PostProcess: the bone slots and the pool.

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub stride: u32,
    pub position: u32,
    pub normal: u32,
    pub uv: [i32; 4],
    pub tex_sets: u16,
    /// (the tangent basis, 0x24 bytes) when the material has a bump map.
    pub tangent: Option<u32>,
    pub weights: u32,
    pub slots: u32,
    /// The flag word.
    pub flags: u32,
}

/// The layout from the mesh's texture-coordinate bits (`*(mesh + 0x54)`, one bit per set) and
/// whether the material has a bump map: position at 0, normal at 0xc, the first stride 0x18; a
/// set takes 8 bytes (the first moving the stride to 0x20), the tangent basis 0x24, then the
/// weights (0x10) and the bone slots (0x10) at the end. `uv_bits` is the mesh byte.
pub fn layout(uv_bits: u8, bump_map: bool) -> Layout {
    let mut flags = 1 | 0x20;
    let mut next: u32 = 0x18;
    let mut uv = [-1i32; 4];
    let mut sets: u16 = 0;
    for (i, slot) in uv.iter_mut().enumerate() {
        if uv_bits & (1 << i) != 0 {
            sets += 1;
            *slot = next as i32;
            flags |= 2 << i;
            next += 8;
        }
    }
    // The first set's offset is 0x18 and the stride after it 0x20, as the engine writes the stride
    // (a later set moves it by 8 more); `next` already has that.
    let mut tangent = None;
    if bump_map {
        flags |= 0x80;
        tangent = Some(next);
        next += 0x24;
    }
    let weights = next;
    Layout { stride: next + 0x20, position: 0, normal: 0xc, uv, tex_sets: sets, tangent, weights, slots: weights + 0x10, flags }
}

/// : a node's number by name among the tree's nodes in the walk's order
/// compared without
/// case. "root" is 0 whatever the tree holds; a name no node has is -1.
pub fn bone_index(names_in_walk_order: &[&str], name: &str) -> i32 {
    if name.eq_ignore_ascii_case("root") {
        return 0;
    }
    names_in_walk_order.iter().position(|n| n.eq_ignore_ascii_case(name)).map_or(-1, |i| i as i32)
}

/// What the slot pass leaves: per vertex the weight and slot floats, the node -> slot map
/// and the slot -> node table.
#[derive(Clone, Debug, PartialEq)]
pub struct Slots {
    pub weights: Vec<[f32; 4]>,
    pub slots: Vec<[f32; 4]>,
    pub node_slot: Vec<f32>,
    pub table: Vec<i16>,
}

/// The last pass of PostProcess: the vertices' four (weight, node) pairs from the loaded rows
/// become pool floats
/// a node gets the next free slot when a non-zero weight first names it. `node_count` sizes the
/// node map. Unused entries keep weight as read and slot -1.0 (0xbf800000, the pool's fill).
pub fn post_process_slots(entries: &[([f32; 4], [i32; 4])], node_count: usize) -> Slots {
    let mut node_slot = vec![-1.0f32; node_count];
    let mut next = 0i32;
    let mut weights = Vec::with_capacity(entries.len() + 1);
    let mut slots = Vec::with_capacity(entries.len() + 1);
    let mut table: Vec<i16> = Vec::new();
    for (w, nodes) in entries {
        let mut row_w = [-1.0f32; 4];
        let mut row_s = [-1.0f32; 4];
        for k in 0..4 {
            row_w[k] = w[k];
            if w[k] != 0.0 {
                let node = nodes[k];
                if let Some(slot) = node_slot.get_mut(node as usize) {
                    if *slot < 0.0 {
                        *slot = next as f32;
                        next += 1;
                    }
                    row_s[k] = *slot;
                    let at = *slot as i32 as usize;
                    if table.len() <= at {
                        table.resize(at + 1, 0);
                    }
                    table[at] = node as i16;
                }
            }
        }
        weights.push(row_w);
        slots.push(row_s);
    }
    // The vertex past the last: slots 0, weights (1, 0, 0, 0) (and a position of 1e6 each).
    weights.push([1.0, 0.0, 0.0, 0.0]);
    slots.push([0.0; 4]);
    Slots { weights, slots, node_slot, table }
}

/// The position PostProcess gives the vertex after the last.
pub const END_VERTEX: V3 = [1_000_000.0; 3];

// PartSkin::Draw and the shell.

/// Which skin draw PartSkin::Draw takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkinPath {
    /// is 0: nothing is drawn.
    None,
    /// RenderSkinned: the fixed-function path with CPU skinning (glDisableClientState
    /// of GL_COLOR_ARRAY first).
    Skinned,
    /// RenderSkinnedVP.
    SkinnedVp,
    /// RenderSkinnedVPBlur, when Draw is called with its argument set.
    SkinnedVpBlur,
}

/// The renderer's switches PartSkin::Draw tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawState {
    /// (1 in the image).
    pub skins_on: bool,
    /// (1).
    pub vertex_programs: bool,
    /// AurNV2xLevelShadersAvailable: (static 2) and
    /// AurBumpyShinyAvailable, whose second branch needs the fragment-shader bit that
    /// GL_ARB_fragment_program also sets (GLRender::InitExtensions), with ARB_vertex_program
    /// EXT_bgra, ARB_multitexture and ARB_texture_cube_map. False only on a card without them.
    pub nv2x_shaders: bool,
    /// is the scene (non-zero while one runs).
    pub scene: bool,
}

impl DrawState {
    pub const AMD: DrawState = DrawState { skins_on: true, vertex_programs: true, nv2x_shaders: true, scene: true };
    /// A card without ARB fragment and vertex programs: RenderSkinned, the CPU skin path.
    pub const NO_PROGRAMS: DrawState = DrawState { nv2x_shaders: false, ..DrawState::AMD };
}

/// PartSkin::Draw's choice (`blur` is its argument).
pub fn draw_path(s: DrawState, blur: bool) -> SkinPath {
    if !s.skins_on {
        return SkinPath::None;
    }
    if !s.vertex_programs || !s.nv2x_shaders || !s.scene {
        SkinPath::Skinned
    } else if !blur {
        SkinPath::SkinnedVp
    } else {
        SkinPath::SkinnedVpBlur
    }
}

/// Whether Draw goes on to the bumped-out shell: the part has a Gob, the Gob's bump
/// is not 0 and the scene runs.
pub fn draws_shell(s: DrawState, gob_bump: Option<f32>) -> bool {
    s.skins_on && gob_bump.is_some_and(|b| b != 0.0) && s.scene
}

/// PartSkin::DrawBumpedOutShell: the vertex-program shell with NV2x shaders, else
/// RenderSkinned again with its bump flag set (its extra list moved out along the normals).
pub fn shell_path(s: DrawState) -> SkinPath {
    if s.nv2x_shaders { SkinPath::SkinnedVp } else { SkinPath::Skinned }
}

// The vertex-program path, NV2x cards only.

/// The program environment parameters RenderSkinnedVP loads for one bone slot: env[0x12 + 3 *
/// slot + r] for r in 0..3 is the row (m[r], m[r + 3], m[r + 6], position[r]) of the bone's
/// matrix. The VP
/// multiplies a vertex by the three rows picked with `attrib[4] * env[16].z`.
pub fn vp_bone_rows(position: V3, m: &M3) -> [[f32; 4]; 3] {
    [[m[0], m[3], m[6], position[0]], [m[1], m[4], m[7], position[1]], [m[2], m[5], m[8], position[2]]]
}

/// The first env parameter of a bone slot's rows.
pub fn vp_bone_env(slot: u32) -> u32 {
    slot * 3 + 0x12
}

/// The switches PartSkin::Draw tests for a class of card. "amd", "intel", "nv2x" and "nvidia" have
/// ARB fragment and vertex programs, so `AurNV2xLevelShadersAvailable` is true and the vertex-program
/// draws are taken; "legacy" has neither and takes RenderSkinned. The renderer implements the CPU
/// skin of the second (src/skin.rs) and the VP draws' skin through the same bone matrices
pub fn draw_state_for_class(class: &str) -> Option<DrawState> {
    match class {
        "amd" | "intel" | "nv2x" | "nvidia" => Some(DrawState::AMD),
        "legacy" => Some(DrawState::NO_PROGRAMS),
        _ => None,
    }
}

// The skins of a loaded model, run the game's way.

/// A skin mesh prepared for [`ExeSkin::skin`]: its rows (PostProcess's slots over the loaded
/// weights), the node table, the tbone and qbone per node in the game's depth-first order and the
/// Pre-resolved per-vertex bone indices and weights computed once in [`ExeSkin::new`] so
/// per-frame CPU skinning skips float-to-int slot casts, table lookups, and dead zero-weight lanes.
#[derive(Clone, Copy, Debug)]
struct FastSkinRow {
    pos: [f32; 3],
    nrm: [f32; 3],
    bones: [u16; 4],
    weights: [f32; 4],
    /// Number of active non-zero valid bones (`0..=4`), packed into indices `0..count`.
    count: u8,
    /// True when the active weights sum to `1.0 ± 1e-4`, allowing `to_model` to be pre-multiplied
    /// directly into the `<= 64` bone matrices once per mesh instead of per vertex.
    unit_weight: bool,
}

/// vertices as the MDL stores them (the skin node's own space).
#[derive(Clone, Debug)]
pub struct ExeSkin {
    /// The model's nodes in `depth_first` order.
    pub order: Vec<usize>,
    pub bones: Bones,
    pub rows: Vec<Row>,
    pub table: Vec<i16>,
    /// The skin's model node.
    pub node: usize,
    /// Every vertex, once: the draw list the skin is run over.
    pub list: Vec<u16>,
    fast_rows: Vec<FastSkinRow>,
}

fn parts_of(model: &tsl_formats::mdl::Model, locals: &[(glam::Vec3, glam::Quat)]) -> Vec<Part> {
    model
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let (p, q) = locals.get(i).copied().unwrap_or((
                glam::Vec3::from(n.position),
                glam::Quat::from_xyzw(n.orientation[1], n.orientation[2], n.orientation[3], n.orientation[0]),
            ));
            Part { position: p.to_array(), orientation: [q.w, q.x, q.y, q.z], parent: n.parent, children: n.children.clone() }
        })
        .collect()
}

pub fn slot_nodes(model: &tsl_formats::mdl::Model, node: usize, skin: &tsl_formats::mdl::Skin) -> std::collections::HashMap<i32, u32> {
    let parts = parts_of(model, &[]);
    let mut out = std::collections::HashMap::new();
    if node >= parts.len() {
        return out;
    }
    let walk = depth_first(&parts, root_of(&parts, node));
    for (k, &slot) in skin.bone_map.iter().enumerate() {
        if slot < 0.0 {
            continue;
        }
        if let Some(&n) = walk.get(k) {
            out.entry(slot as i32).or_insert(n as u32);
        }
    }
    out
}

/// Reusable per-frame scratch buffers for [`ExeSkin::skin_into`] and [`ExeSkin::skin_into_direct`]
/// so CPU skinning performs zero heap allocations per frame across all visible creatures.
#[derive(Default)]
pub struct SkinScratch {
    acc: Vec<(V3, Q)>,
    bone_mats: Vec<glam::Mat3A>,
    bone_pos: Vec<glam::Vec3A>,
    model_mats: Vec<glam::Mat3A>,
    model_pos: Vec<glam::Vec3A>,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
}

impl ExeSkin {
    /// the game's rows for a mesh: `bones` and `weights` are the loaded per-vertex (model node
    /// weight) pairs (a weight of 0 where the slot named no node). None when the tree doesn't
    /// walk to every node or the vertices don't fit the 16-bit index lists.
    pub fn new(
        model: &tsl_formats::mdl::Model,
        node: usize,
        skin: &tsl_formats::mdl::Skin,
        positions: &[[f32; 3]],
        normals: &[[f32; 3]],
        bones: &[[u32; 4]],
        weights: &[[f32; 4]],
    ) -> Option<ExeSkin> {
        let n = positions.len();
        if n == 0 || n > 0xffff || normals.len() != n || bones.len() != n || weights.len() != n || model.nodes.is_empty() {
            return None;
        }
        let parts = parts_of(model, &[]);
        let order = depth_first(&parts, root_of(&parts, node));
        if order.len() != model.nodes.len() {
            return None;
        }
        let mut dfs_of = vec![0usize; model.nodes.len()];
        for (k, &i) in order.iter().enumerate() {
            dfs_of[i] = k;
        }
        // The loader's arrays are in the file's node order, which is the walk's.
        let tbone: Vec<V3> = (0..order.len()).map(|k| skin.tbones.get(k).copied().unwrap_or([0.0; 3])).collect();
        let qbone: Vec<Q> = (0..order.len()).map(|k| skin.qbones.get(k).copied().unwrap_or([0.0; 4])).collect();
        let entries: Vec<([f32; 4], [i32; 4])> =
            (0..n).map(|v| (weights[v], [0, 1, 2, 3].map(|k| dfs_of.get(bones[v][k] as usize).copied().unwrap_or(0) as i32))).collect();
        let slots = post_process_slots(&entries, order.len());
        let rows: Vec<Row> = (0..n).map(|v| Row { position: positions[v], normal: normals[v], weights: slots.weights[v], slots: slots.slots[v] }).collect();
        let max_bone = order.len();
        let fast_rows: Vec<FastSkinRow> = rows
            .iter()
            .map(|row| {
                let mut fb = [0u16; 4];
                let mut fw = [0.0f32; 4];
                let mut count = 0usize;
                let mut sum_w = 0.0f32;
                for k in 0..4 {
                    let w = row.weights[k];
                    if w == 0.0 || row.slots[k] < 0.0 {
                        continue;
                    }
                    let Some(&node_i) = slots.table.get(row.slots[k] as i64 as usize) else { continue };
                    if node_i < 0 {
                        continue;
                    }
                    let bi = node_i as usize;
                    if bi >= max_bone || bi > u16::MAX as usize {
                        continue;
                    }
                    fb[count] = bi as u16;
                    fw[count] = w;
                    sum_w += w;
                    count += 1;
                }
                FastSkinRow {
                    pos: row.position,
                    nrm: row.normal,
                    bones: fb,
                    weights: fw,
                    count: count as u8,
                    unit_weight: count > 0 && (sum_w - 1.0).abs() < 1e-4,
                }
            })
            .collect();
        Some(ExeSkin { order, bones: Bones { tbone, qbone }, rows, table: slots.table, node, list: (0..n as u32).map(|v| v as u16).collect(), fast_rows })
    }

    /// The skinned vertices in the skin node's space for the pose `locals` (a position and
    /// orientation per model node).
    pub fn skin(&self, model: &tsl_formats::mdl::Model, locals: &[(glam::Vec3, glam::Quat)]) -> Skinned {
        let parts = parts_of(model, locals);
        let frames = bone_frames(&parts, self.node, &self.bones);
        let mut out = Skinned::default();
        cpu_skin(&self.rows, &self.table, &frames, std::slice::from_ref(&self.list), &[], None, &mut out);
        out.positions.truncate(self.list.len());
        out.normals.truncate(self.list.len());
        out
    }

    /// Computes both skin-space and pre-multiplied model-space `Mat3A`/`Vec3A` bone palettes
    /// directly into `scratch` without allocating or cloning `model.nodes`.
    fn fill_bone_palettes(
        &self,
        model: &tsl_formats::mdl::Model,
        locals: &[(glam::Vec3, glam::Quat)],
        to_model: glam::Mat4,
        scratch: &mut SkinScratch,
    ) {
        let node_local = |idx: usize| -> (V3, Q) {
            if let Some(&(p, q)) = locals.get(idx) {
                (p.to_array(), [q.w, q.x, q.y, q.z])
            } else {
                let n = &model.nodes[idx];
                (n.position, n.orientation)
            }
        };
        let (p0, o0) = node_local(self.node);
        let mut inv_q = [-o0[0], o0[1], o0[2], o0[3]];
        let mut inv_pos = rotate(inv_q, [-p0[0], -p0[1], -p0[2]]);
        let mut cur = self.node;
        while let Some(parent) = model.nodes[cur].parent {
            cur = parent;
            let (pp, op) = node_local(cur);
            let qp = [-op[0], op[1], op[2], op[3]];
            let turned = rotate(qp, [-pp[0], -pp[1], -pp[2]]);
            inv_pos = add(rotate(inv_q, turned), inv_pos);
            inv_q = qmul(qp, inv_q);
        }

        let n_nodes = model.nodes.len();
        scratch.acc.resize(n_nodes, ([0.0; 3], [1.0, 0.0, 0.0, 0.0]));
        scratch.bone_mats.clear();
        scratch.bone_pos.clear();
        scratch.model_mats.clear();
        scratch.model_pos.clear();
        let n_bones = self.order.len();
        scratch.bone_mats.reserve(n_bones);
        scratch.bone_pos.reserve(n_bones);
        scratch.model_mats.reserve(n_bones);
        scratch.model_pos.reserve(n_bones);

        let to_m3 = glam::Mat3A::from_mat4(to_model);
        let to_t = glam::Vec3A::from(to_model.w_axis.truncate());

        for (dfs_idx, &node_idx) in self.order.iter().enumerate() {
            let (p_parent, q_parent) = match model.nodes[node_idx].parent {
                Some(parent) if dfs_idx > 0 => scratch.acc[parent],
                _ => (inv_pos, inv_q),
            };
            let (np, no) = node_local(node_idx);
            let p_cur = add(p_parent, rotate(q_parent, np));
            let q_cur = qmul(no, q_parent);
            scratch.acc[node_idx] = (p_cur, q_cur);

            let t = self.bones.tbone.get(dfs_idx).copied().unwrap_or([0.0; 3]);
            let qb = self.bones.qbone.get(dfs_idx).copied().unwrap_or([0.0; 4]);
            let bp = glam::Vec3A::from(add(rotate(q_cur, t), p_cur));
            let nq = qmul(qb, q_cur);
            let m = axes(nq);
            let bm = glam::Mat3A::from_cols(
                glam::Vec3A::new(m[0], m[1], m[2]),
                glam::Vec3A::new(m[3], m[4], m[5]),
                glam::Vec3A::new(m[6], m[7], m[8]),
            );
            scratch.bone_pos.push(bp);
            scratch.bone_mats.push(bm);
            scratch.model_mats.push(to_m3 * bm);
            scratch.model_pos.push(to_m3 * bp + to_t);
        }
    }

    /// Zero-allocation SIMD-friendly CPU skinning writing `(position, normal)` directly into
    /// caller-owned storage via `write(vertex_idx, pos, nrm)`. Uses pre-resolved `u16` bone
    /// indices, pre-multiplied `to_model` bone matrices, and a 1-bone fast path (skipping
    /// redundant per-vertex normal normalization since `shader.wgsl::vs_main` normalizes).
    #[inline]
    pub fn skin_into_direct(
        &self,
        model: &tsl_formats::mdl::Model,
        locals: &[(glam::Vec3, glam::Quat)],
        to_model: glam::Mat4,
        scratch: &mut SkinScratch,
        normalize_normals: bool,
        mut write: impl FnMut(usize, [f32; 3], [f32; 3]),
    ) {
        self.fill_bone_palettes(model, locals, to_model, scratch);
        let to_m3 = glam::Mat3A::from_mat4(to_model);
        let to_t = glam::Vec3A::from(to_model.w_axis.truncate());
        let m_mats = &scratch.model_mats;
        let m_pos = &scratch.model_pos;
        let b_mats = &scratch.bone_mats;
        let b_pos = &scratch.bone_pos;

        for (v_idx, row) in self.fast_rows.iter().enumerate() {
            let rp = glam::Vec3A::from(row.pos);
            let rn = glam::Vec3A::from(row.nrm);
            let (p, n) = if row.count == 1 && row.unit_weight {
                let bi = row.bones[0] as usize;
                (m_mats[bi] * rp + m_pos[bi], m_mats[bi] * rn)
            } else if row.count == 0 {
                (to_m3 * rp + to_t, to_m3 * rn)
            } else if row.unit_weight {
                let mut p = glam::Vec3A::ZERO;
                let mut n = glam::Vec3A::ZERO;
                for k in 0..row.count as usize {
                    let bi = row.bones[k] as usize;
                    let w = row.weights[k];
                    p += (m_mats[bi] * rp + m_pos[bi]) * w;
                    n += (m_mats[bi] * rn) * w;
                }
                (p, n)
            } else {
                let mut p = glam::Vec3A::ZERO;
                let mut n = glam::Vec3A::ZERO;
                for k in 0..row.count as usize {
                    let bi = row.bones[k] as usize;
                    let w = row.weights[k];
                    p += (b_mats[bi] * rp + b_pos[bi]) * w;
                    n += (b_mats[bi] * rn) * w;
                }
                (to_m3 * p + to_t, to_m3 * n)
            };
            let n_out = if normalize_normals { n.normalize_or_zero() } else { n };
            write(v_idx, p.into(), n_out.into());
        }
    }

    /// Zero-allocation fast CPU skinning writing directly into `scratch.positions` and
    /// `scratch.normals` in model space (`to_model`).
    pub fn skin_into(
        &self,
        model: &tsl_formats::mdl::Model,
        locals: &[(glam::Vec3, glam::Quat)],
        to_model: glam::Mat4,
        scratch: &mut SkinScratch,
    ) {
        let n_verts = self.fast_rows.len();
        scratch.positions.resize(n_verts, [0.0; 3]);
        scratch.normals.resize(n_verts, [0.0; 3]);
        let mut pos_out = std::mem::take(&mut scratch.positions);
        let mut nrm_out = std::mem::take(&mut scratch.normals);
        self.skin_into_direct(model, locals, to_model, scratch, true, |i, p, n| {
            pos_out[i] = p;
            nrm_out[i] = n;
        });
        scratch.positions = pos_out;
        scratch.normals = nrm_out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_w_leaves_a_vector_alone() {
        assert_eq!(rotate([1.0, 0.0, 0.0, 0.0], [1.0, 2.0, 3.0]), [1.0, 2.0, 3.0]);
        assert_eq!(rotate([-1.0, 0.1, 0.2, 0.3], [1.0, 2.0, 3.0]), [1.0, 2.0, 3.0]);
    }

    #[test]
    fn a_quarter_turn_about_z() {
        // w = x = 0, z = y = ... (0.7071, 0, 0, 0.7071) turns x onto y.
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let r = rotate([h, 0.0, 0.0, h], [1.0, 0.0, 0.0]);
        assert!((r[0]).abs() < 1e-6 && (r[1] - 1.0).abs() < 1e-6 && r[2].abs() < 1e-6, "{r:?}");
        let m = axes([h, 0.0, 0.0, h]);
        // of x through the axes agrees with the turn.
        let t = mat_apply(&m, [1.0, 0.0, 0.0]);
        assert!(t[0].abs() < 1e-6 && (t[1] - 1.0).abs() < 1e-6, "{t:?}");
    }

    #[test]
    fn axes_of_the_identity_are_the_identity() {
        assert_eq!(axes([1.0, 0.0, 0.0, 0.0]), [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn product_with_the_identity() {
        let q = [0.5, 0.5, 0.5, 0.5];
        assert_eq!(qmul([1.0, 0.0, 0.0, 0.0], q), q);
        assert_eq!(qmul(q, [1.0, 0.0, 0.0, 0.0]), q);
    }

    fn chain() -> Vec<Part> {
        let id = [1.0, 0.0, 0.0, 0.0];
        vec![
            Part { position: [0.0, 0.0, 1.0], orientation: id, parent: None, children: vec![1, 2] },
            Part { position: [0.0, 0.5, 0.0], orientation: id, parent: Some(0), children: vec![3] },
            Part { position: [0.0, -0.5, 0.0], orientation: id, parent: Some(0), children: vec![] },
            Part { position: [0.25, 0.0, 0.0], orientation: id, parent: Some(1), children: vec![] },
        ]
    }

    #[test]
    fn depth_first_lists_a_node_then_its_children() {
        assert_eq!(depth_first(&chain(), 0), vec![0, 1, 3, 2]);
        assert_eq!(root_of(&chain(), 3), 0);
    }

    #[test]
    fn a_skin_at_rest_stays_where_it_is() {
        // The skin is node 1; its inverse chain carries the model into its space, and with the
        // bones at their rest (tbone = minus the rest position) a vertex goes nowhere.
        let parts = chain();
        let (pos, q) = inverse_chain(&parts, 1);
        assert_eq!(q, [1.0, 0.0, 0.0, 0.0]); // (-1)(-1): each level negates w
        assert_eq!(pos, [0.0, -0.5, -1.0]);
        let order = depth_first(&parts, 0);
        let mut bones = Bones::default();
        // Rest positions in the model's space: 0 (0,0,1); 1 (0,.5,1); 3 (.25,.5,1); 2 (0,-.5,1).
        let model = [[0.0, 0.0, 1.0], [0.0, 0.5, 1.0], [0.25, 0.5, 1.0], [0.0, -0.5, 1.0]];
        for _ in &order {
            bones.qbone.push([1.0, 0.0, 0.0, 0.0]);
        }
        for (i, &n) in order.iter().enumerate() {
            let _ = i;
            let m = model[match n { 0 => 0, 1 => 1, 3 => 2, _ => 3 }];
            bones.tbone.push([-m[0], -m[1], -m[2]]);
        }
        let f = bone_frames(&parts, 1, &bones);
        // Node 1 (second in the walk): the chain gives (0.5 up the walk's own offset) and the
        // tbone cancels it: its matrix is the identity and its position is where the vertex
        // would be at rest in the skin's space.
        assert_eq!(f.matrices[1], [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
        assert_eq!(f.positions.len(), 4);
    }

    #[test]
    fn bone_names_are_numbered_by_the_walk_and_root_is_zero() {
        let names = ["rootdummy", "Pelvis_Bone", "lbicep", "head"];
        assert_eq!(bone_index(&names, "ROOT"), 0);
        assert_eq!(bone_index(&names, "root"), 0);
        assert_eq!(bone_index(&names, "pelvis_bone"), 1);
        assert_eq!(bone_index(&names, "HEAD"), 3);
        assert_eq!(bone_index(&names, "neck"), -1);
        assert_eq!(bone_index(&[], "neck"), -1);
    }

    #[test]
    fn vp_rows_are_the_matrix_columns_and_the_position() {
        let m = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
        let rows = vp_bone_rows([10.0, 11.0, 12.0], &m);
        assert_eq!(rows[0], [1.0, 4.0, 7.0, 10.0]);
        assert_eq!(rows[1], [2.0, 5.0, 8.0, 11.0]);
        assert_eq!(rows[2], [3.0, 6.0, 9.0, 12.0]);
        // Slot 0 starts at env[18], each slot takes three.
        assert_eq!((vp_bone_env(0), vp_bone_env(1), vp_bone_env(16)), (0x12, 0x15, 0x42));
        assert_eq!(draw_state_for_class("nv2x"), Some(DrawState::AMD));
        assert_eq!(draw_state_for_class("amd"), Some(DrawState::AMD));
        assert_eq!(draw_state_for_class("legacy"), Some(DrawState::NO_PROGRAMS));
        assert_eq!(draw_state_for_class("voodoo"), None);
    }

    #[test]
    fn slots_are_handed_out_in_first_use_order() {
        let entries = [
            ([0.5, 0.5, 0.0, 0.0], [7, 3, 0, 0]),
            ([1.0, 0.0, 0.0, 0.0], [3, 0, 0, 0]),
            ([0.25, 0.25, 0.25, 0.25], [9, 7, 3, 5]),
        ];
        let s = post_process_slots(&entries, 12);
        assert_eq!(s.slots[0], [0.0, 1.0, -1.0, -1.0]);
        assert_eq!(s.slots[1], [1.0, -1.0, -1.0, -1.0]);
        assert_eq!(s.slots[2], [2.0, 0.0, 1.0, 3.0]);
        assert_eq!(s.table, vec![7, 3, 9, 5]);
        assert_eq!(s.node_slot[7], 0.0);
        assert_eq!(s.node_slot[0], -1.0);
        // The vertex past the last.
        assert_eq!(s.weights[3], [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(s.slots[3], [0.0; 4]);
        // The weights are the loaded ones, zero included; an unused entry's slot stays -1.
        assert_eq!(s.weights[0], [0.5, 0.5, 0.0, 0.0]);
    }

    #[test]
    fn layout_follows_the_offsets_postprocess_writes() {
        // One texture set, no bump map: position 0, normal 0xc, uv 0x18, then the weights at 0x20.
        let l = layout(1, false);
        assert_eq!((l.position, l.normal, l.uv[0], l.weights, l.slots, l.stride), (0, 0xc, 0x18, 0x20, 0x30, 0x40));
        assert_eq!(l.flags, 1 | 0x20 | 2);
        // No sets: the weights follow the normal's 0x18.
        let l = layout(0, false);
        assert_eq!((l.weights, l.slots, l.stride, l.uv), (0x18, 0x28, 0x38, [-1; 4]));
        // Two sets and a bump map: the basis after the second set.
        let l = layout(0b11, true);
        assert_eq!((l.uv[0], l.uv[1], l.tangent, l.weights, l.stride), (0x18, 0x20, Some(0x28), 0x4c, 0x6c));
        assert_eq!(l.flags & 0x80, 0x80);
    }

    #[test]
    fn draw_path_follows_the_vertex_program_switches() {
        assert_eq!(draw_path(DrawState::NO_PROGRAMS, false), SkinPath::Skinned);
        assert_eq!(draw_path(DrawState::NO_PROGRAMS, true), SkinPath::Skinned);
        let nv = DrawState::AMD;
        assert_eq!(draw_path(nv, false), SkinPath::SkinnedVp);
        assert_eq!(draw_path(nv, true), SkinPath::SkinnedVpBlur);
        assert_eq!(draw_path(DrawState { skins_on: false, ..nv }, false), SkinPath::None);
        assert_eq!(draw_path(DrawState { scene: false, ..nv }, false), SkinPath::Skinned);
        assert_eq!(draw_path(DrawState { vertex_programs: false, ..nv }, false), SkinPath::Skinned);
        assert!(draws_shell(DrawState::AMD, Some(0.02)));
        assert!(!draws_shell(DrawState::AMD, Some(0.0)));
        assert!(!draws_shell(DrawState::AMD, None));
        assert_eq!(shell_path(DrawState::NO_PROGRAMS), SkinPath::Skinned);
        assert_eq!(shell_path(nv), SkinPath::SkinnedVp);
    }

    #[test]
    fn the_extra_list_alone_moves_out_along_the_normals() {
        // One bone at the identity; a row with weight 1 on slot 0 (the extra list reads the low
        // word of the slot float: slot 0.0 is word 0).
        let frames = BoneFrames { positions: vec![[0.0; 3]], matrices: vec![axes([1.0, 0.0, 0.0, 0.0])], orientations: vec![[1.0, 0.0, 0.0, 0.0]] };
        let rows = [Row { position: [1.0, 2.0, 3.0], normal: [0.0, 0.0, 1.0], weights: [1.0, 0.0, 0.0, 0.0], slots: [0.0, -1.0, -1.0, -1.0] }];
        let table = [0i16];
        let mut plain = Skinned::default();
        cpu_skin(&rows, &table, &frames, &[vec![0]], &[], Some(0.5), &mut plain);
        assert_eq!(plain.positions[0], [1.0, 2.0, 3.0]);
        let mut shell = Skinned::default();
        cpu_skin(&rows, &table, &frames, &[], &[0], Some(0.5), &mut shell);
        assert_eq!(shell.positions[0], [1.0, 2.0, 3.5]);
        assert_eq!(shell.normals[0], [0.0, 0.0, 1.0]);
    }

    #[test]
    fn zero_bone_skin_preserves_rest_pose_instead_of_collapsing_to_origin() {
        // Models retail `n_jedirobef.mdl` torso/arms skin meshes whose bone_map has 0 valid entries
        // (all vertex weights == 0.0, empty slot table).
        let frames = BoneFrames::default();
        let rows = [
            Row { position: [0.35, -0.12, 1.25], normal: [0.0, 1.0, 0.0], weights: [0.0; 4], slots: [-1.0; 4] },
            Row { position: [-0.42, 0.08, 1.10], normal: [0.0, 0.0, 1.0], weights: [0.0; 4], slots: [-1.0; 4] },
        ];
        let mut out = Skinned::default();
        cpu_skin(&rows, &[], &frames, &[vec![0, 1]], &[], None, &mut out);
        assert_eq!(out.positions[0], [0.35, -0.12, 1.25]);
        assert_eq!(out.normals[0], [0.0, 1.0, 0.0]);
        assert_eq!(out.positions[1], [-0.42, 0.08, 1.10]);
        assert_eq!(out.normals[1], [0.0, 0.0, 1.0]);

        // Extra shell list on a 0-bone mesh must also bump from rest pose along rest normal.
        let mut shell = Skinned::default();
        cpu_skin(&rows, &[], &frames, &[], &[0], Some(0.1), &mut shell);
        for (got, want) in shell.positions[0].iter().zip([0.35f32, -0.02, 1.25]) {
            assert!((got - want).abs() < 1e-6, "got {got}, want {want}");
        }
        assert_eq!(shell.normals[0], [0.0, 1.0, 0.0]);
    }

    #[test]
    fn skin_into_matches_exe_skin_exactly() {
        use tsl_formats::mdl::{Game, Model, Node, Part, Skin};
        let make_node = |idx: u16, name: &str, pos: [f32; 3], ori: [f32; 4], parent: Option<usize>, children: Vec<usize>| Node {
            flags: 1,
            supernode: idx,
            name_index: idx,
            name: name.to_string(),
            parent,
            position: pos,
            orientation: ori,
            children,
            controllers: Vec::new(),
            part: Part::None,
        };
        let model = Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "test_skin".into(),
            supermodel: None,
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 4,
            child_model_count: 0,
            bounding_box: [[0.0; 3], [0.0; 3]],
            radius: 1.0,
            animation_scale: 1.0,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["root".into(), "spine".into(), "skin_node".into(), "arm".into()],
            nodes: vec![
                make_node(0, "root", [0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], None, vec![1, 2]),
                make_node(1, "spine", [0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 0.0], Some(0), vec![3]),
                make_node(2, "skin_node", [0.1, -0.2, 0.3], [0.9238795, 0.0, 0.0, 0.3826834], Some(0), vec![]),
                make_node(3, "arm", [0.4, 0.0, 0.2], [0.7071068, 0.7071068, 0.0, 0.0], Some(1), vec![]),
            ],
            animations: Vec::new(),
        };
        let skin = Skin {
            weights_offset: None,
            indices_offset: None,
            bone_map: vec![0.0, 1.0, 2.0, 3.0],
            qbones: vec![
                [1.0, 0.0, 0.0, 0.0],
                [0.9659258, 0.0, 0.25881904, 0.0],
                [1.0, 0.0, 0.0, 0.0],
                [0.8660254, 0.0, 0.0, 0.5],
            ],
            tbones: vec![[0.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 0.0, 0.0], [-0.4, 0.0, -1.2]],
            bone_constants: Vec::new(),
            bones: [0; 16],
        };
        let positions = [[0.2, 0.3, 1.1], [-0.5, 0.1, 1.4], [0.0, 0.0, 0.0]];
        let normals = [[0.0, 1.0, 0.0], [0.6, 0.0, 0.8], [0.0, 0.0, 1.0]];
        let bones = [[1, 3, 0, 0], [3, 0, 0, 0], [0, 0, 0, 0]];
        let weights = [[0.65, 0.35, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0]];
        let exe = ExeSkin::new(&model, 2, &skin, &positions, &normals, &bones, &weights).expect("exe skin");
        let locals = vec![
            (glam::Vec3::new(0.05, -0.02, 0.1), glam::Quat::from_rotation_z(0.35)),
            (glam::Vec3::new(0.0, 0.05, 1.02), glam::Quat::from_rotation_x(0.42)),
            (glam::Vec3::new(0.12, -0.18, 0.31), glam::Quat::from_rotation_y(-0.25)),
            (glam::Vec3::new(0.38, 0.04, 0.22), glam::Quat::from_euler(glam::EulerRot::XYZ, 0.3, -0.5, 0.7)),
        ];
        let to_model = glam::Mat4::from_rotation_translation(
            glam::Quat::from_rotation_z(0.8),
            glam::Vec3::new(1.5, -2.0, 0.75),
        );
        let ref_out = exe.skin(&model, &locals);
        let mut scratch = SkinScratch::default();
        exe.skin_into(&model, &locals, to_model, &mut scratch);
        assert_eq!(scratch.positions.len(), ref_out.positions.len());
        for (i, ((rp, rn), (fp, fnrm))) in ref_out
            .positions
            .iter()
            .zip(&ref_out.normals)
            .zip(scratch.positions.iter().zip(&scratch.normals))
            .enumerate()
        {
            let want_p = to_model.transform_point3(glam::Vec3::from(*rp)).to_array();
            let want_n = to_model.transform_vector3(glam::Vec3::from(*rn)).normalize_or_zero().to_array();
            for c in 0..3 {
                assert!((fp[c] - want_p[c]).abs() < 1e-4, "v{i} pos[{c}]: got {} want {}", fp[c], want_p[c]);
                assert!((fnrm[c] - want_n[c]).abs() < 1e-4, "v{i} nrm[{c}]: got {} want {}", fnrm[c], want_n[c]);
            }
        }
    }
}
