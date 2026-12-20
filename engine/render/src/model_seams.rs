// The negated compares are the game's: a NaN takes the branch the x87 flags send it down.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::aur_math::{Q4, V3, add, conjugate, rotate, scale, sub};

#[inline]
fn w(x: f32) -> f64 {
    f64::from(x)
}

#[inline]
fn r(x: f64) -> f32 {
    x as f32
}

/// MdlNode flags: a trimesh's bits (AsMdlNodeTriMesh), a skin's (AsMdlNodeSkin), a lightsaber's
/// (AsMdlNodeLightsaber).
pub const TRIMESH: u16 = 0x21;
pub const SKIN: u16 = 0x61;
pub const LIGHTSABER: u16 = 0x821;

/// What reads of a model's node tree.
pub trait SeamNodes {
    fn children(&self, node: usize) -> Vec<usize>;
    /// +0 (a signed short: the casts compare `flags & mask == mask`).
    fn flags(&self, node: usize) -> u16;
    /// The trimesh header's render byte.
    fn render(&self, node: usize) -> u8;
}

pub fn collect_meshes<T: SeamNodes + ?Sized>(tree: &T, node: usize, list: &mut Vec<usize>) -> i32 {
    let mut skins = 0i32;
    for child in tree.children(node) {
        let flags = tree.flags(child);
        if flags & LIGHTSABER == LIGHTSABER {
            continue;
        }
        if flags & TRIMESH == TRIMESH && tree.render(child) != 0 {
            list.push(child);
            if flags & SKIN == SKIN {
                skins = skins.wrapping_add(1);
            }
        }
        skins = collect_meshes(tree, child, list).wrapping_add(skins);
    }
    skins
}

/// : the vector as it is for a divisor equal to 0
/// (a NaN divides), else times `1 / divisor` (a float) through vectorComponentMult.
pub fn divide(v: V3, divisor: f32) -> V3 {
    if divisor == 0.0 {
        return v;
    }
    scale(r(1.0 / w(divisor)), v)
}

/// A mesh as the weld reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct SeamMesh {
    /// The node's position and orientation, then each parent's up to
    /// the root's.
    pub chain: Vec<(V3, Q4)>,
    /// (a signed short).
    pub count: i16,
    pub stride: i32,
    pub position: i32,
    pub normal: i32,
    pub base: i32,
}

impl SeamMesh {
    /// The pool offset of row `row`'s field at `offset`: `row × stride + offset + base` in 32 bits.
    pub fn at(&self, row: i32, offset: i32) -> i32 {
        row.wrapping_mul(self.stride).wrapping_add(offset).wrapping_add(self.base)
    }
}

/// The model's vertex pool as the weld sees it (GLRender::LockPool's base plus a byte offset).
pub trait VertexPool {
    fn read(&self, at: i32) -> V3;
    fn write(&mut self, at: i32, v: V3);
}

/// The weld's frame of a mesh: from the origin and the identity, for the node and each parent in
/// turn, the point turned by the node's orientation and moved by its
/// position, and the orientation `node · acc` (the product written out, each part summed in the game's
/// order and stored: particles/x87.rs `turn_by`). No scale.
pub fn object_frame(chain: &[(V3, Q4)], snap: bool) -> (V3, Q4) {
    let mut p: V3 = [0.0; 3];
    let mut q: Q4 = [1.0, 0.0, 0.0, 0.0];
    for &(position, orientation) in chain {
        p = add(rotate(orientation, p, snap), position);
        q = crate::particles::x87::turn_by(orientation, q);
    }
    (p, q)
}

/// 0.001 as the engine compares with it.
pub const SEAM: f64 = 0.001_000_000_047_497_451_3;

/// The absolute value the weld writes out: `-d` (fchs, stored) under 0, else `d`.
fn abs_quiet(d: f32) -> f32 {
    if d < 0.0 { r(-w(d)) } else { d }
}

pub fn weld(meshes: &[SeamMesh], pool: &mut dyn VertexPool, snap: bool) {
    let frames: Vec<(V3, Q4)> = meshes.iter().map(|m| object_frame(&m.chain, snap)).collect();
    let n = meshes.len() as i32;
    let mut i = 0i32;
    while i < n - 1 {
        let mi = &meshes[i as usize];
        let (pi, qi) = frames[i as usize];
        for v in 0..i32::from(mi.count) {
            let point = add(pi, rotate(qi, pool.read(mi.at(v, mi.position)), snap));
            let mut slots: Vec<(i32, usize)> = vec![(mi.at(v, mi.normal), i as usize)];
            let mut sum = rotate(qi, pool.read(slots[0].0), snap);
            for (j, mj) in meshes.iter().enumerate() {
                if j as i32 == i {
                    continue;
                }
                let (pj, qj) = frames[j];
                for u in 0..=i32::from(mj.count) {
                    let other = add(pj, rotate(qj, pool.read(mj.at(u, mj.position)), snap));
                    let d = sub(other, point);
                    if w(abs_quiet(d[0])) < SEAM && w(abs_quiet(d[1])) < SEAM && w(abs_quiet(d[2])) < SEAM {
                        let slot = mj.at(u, mj.normal);
                        slots.push((slot, j));
                        sum = add(sum, rotate(qj, pool.read(slot), snap));
                    }
                }
            }
            if slots.len() != 1 {
                let average = tsl_world::object::normalize(divide(sum, slots.len() as i32 as f32));
                for &(slot, owner) in &slots {
                    let back = conjugate(frames[owner].1);
                    pool.write(slot, rotate(back, average, snap));
                }
            }
        }
        i += 1;
    }
}

pub struct BytePool(pub Vec<u8>);

impl VertexPool for BytePool {
    fn read(&self, at: i32) -> V3 {
        let Ok(at) = usize::try_from(at) else {
            return [0.0; 3];
        };
        let Some(bytes) = self.0.get(at..at + 12) else {
            return [0.0; 3];
        };
        [0, 1, 2].map(|k| f32::from_le_bytes([bytes[4 * k], bytes[4 * k + 1], bytes[4 * k + 2], bytes[4 * k + 3]]))
    }

    fn write(&mut self, at: i32, v: V3) {
        let Ok(at) = usize::try_from(at) else {
            return;
        };
        if let Some(bytes) = self.0.get_mut(at..at + 12) {
            for k in 0..3 {
                bytes[4 * k..4 * k + 4].copy_from_slice(&v[k].to_le_bytes());
            }
        }
    }
}

/// A binary model's node tree as reads it.
struct ModelNodes<'a>(&'a tsl_formats::mdl::Model);

impl SeamNodes for ModelNodes<'_> {
    fn children(&self, node: usize) -> Vec<usize> {
        self.0.nodes.get(node).map(|n| n.children.clone()).unwrap_or_default()
    }

    fn flags(&self, node: usize) -> u16 {
        self.0.nodes.get(node).map_or(0, |n| n.flags)
    }

    fn render(&self, node: usize) -> u8 {
        self.0.nodes.get(node).and_then(|n| n.mesh()).map_or(0, |m| m.render as u8)
    }
}

/// The geometry header's type byte.
pub const GEOMETRY_TYPE: usize = 12 + 0x4c;

/// What NewCAurObject's weld does to a binary model, once (redemption runs it when it loads the model:
/// the engine runs it at every Gob made of the model, and a second pass over welded normals changes them
/// only by rounding). `mdl` and `mdx` are the files' bytes: the gate is the geometry type byte's 0x80
/// bit (set: no weld) and a skin among the collected meshes; the pool is the MDX (a mesh's is
/// its rows' offset in it); afterwards each welded mesh's normals are read back from its rows into its
/// vertex data. Answers the meshes welded over (0 when nothing ran). An ASCII model has no MDX here
/// and is left as it is.
pub fn weld_model(model: &mut tsl_formats::mdl::Model, mdl: &[u8], mdx: &[u8]) -> usize {
    if mdl.get(..4) != Some(&[0, 0, 0, 0]) || mdl.get(GEOMETRY_TYPE).is_none_or(|t| t & 0x80 != 0) || model.nodes.is_empty() {
        return 0;
    }
    let mut list = Vec::new();
    if collect_meshes(&ModelNodes(model), 0, &mut list) == 0 {
        return 0;
    }
    let absent = |o: Option<u32>| o.map_or(-1, |o| o as i32);
    let meshes: Vec<SeamMesh> = list
        .iter()
        .map(|&k| {
            let mut chain = Vec::new();
            let mut at = Some(k);
            while let Some(i) = at {
                let n = &model.nodes[i];
                chain.push((n.position, n.orientation));
                at = n.parent;
            }
            let mesh = model.nodes[k].mesh().expect("collected meshes are meshes");
            SeamMesh {
                chain,
                count: mesh.vertices.len() as i16,
                stride: mesh.layout.stride as i32,
                position: absent(mesh.layout.position),
                normal: absent(mesh.layout.normal),
                base: mesh.mdx_offset as i32,
            }
        })
        .collect();
    let mut pool = BytePool(mdx.to_vec());
    weld(&meshes, &mut pool, true);
    for (&k, m) in list.iter().zip(&meshes) {
        let tsl_formats::mdl::Part::Mesh(mesh) = &mut model.nodes[k].part else { continue };
        if m.normal < 0 {
            continue;
        }
        for (row, n) in mesh.vertex_data.normals.iter_mut().enumerate() {
            *n = pool.read(m.at(row as i32, m.normal));
        }
    }
    list.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nodes(Vec<(u16, u8, Vec<usize>)>);

    impl SeamNodes for Nodes {
        fn children(&self, node: usize) -> Vec<usize> {
            self.0[node].2.clone()
        }
        fn flags(&self, node: usize) -> u16 {
            self.0[node].0
        }
        fn render(&self, node: usize) -> u8 {
            self.0[node].1
        }
    }

    #[test]
    fn the_collector_skips_lightsabers_and_unrendered_meshes() {
        // root -> [skin, trimesh (not rendered) -> [skin], saber -> [skin], dummy -> [trimesh]]
        let t = Nodes(vec![
            (1, 0, vec![1, 2, 4, 6]),
            (SKIN, 1, vec![]),
            (TRIMESH, 0, vec![3]),
            (SKIN, 1, vec![]),
            (LIGHTSABER, 1, vec![5]),
            (SKIN, 1, vec![]),
            (1, 0, vec![7]),
            (TRIMESH, 1, vec![]),
        ]);
        let mut list = Vec::new();
        assert_eq!(collect_meshes(&t, 0, &mut list), 2);
        assert_eq!(list, [1, 3, 7]);
    }

    #[test]
    fn divide_by_zero_copies() {
        assert_eq!(divide([2.0, 4.0, 6.0], 0.0), [2.0, 4.0, 6.0]);
        assert_eq!(divide([2.0, 4.0, 6.0], 2.0), [1.0, 2.0, 3.0]);
    }

    /// Two meshes of one row each (plus a padding row), rows of position and normal (24 bytes).
    fn pool_of(rows: &[(V3, V3)]) -> BytePool {
        let mut bytes = Vec::new();
        for (p, n) in rows {
            for c in p.iter().chain(n) {
                bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        BytePool(bytes)
    }

    fn mesh(base: i32, count: i16) -> SeamMesh {
        SeamMesh { chain: vec![([0.0; 3], [1.0, 0.0, 0.0, 0.0])], count, stride: 24, position: 0, normal: 12, base }
    }

    #[test]
    fn coincident_vertices_share_their_averaged_normal() {
        let pad = ([1e7, 1e7, 1e7], [0.0; 3]);
        let mut pool = pool_of(&[([0.0; 3], [1.0, 0.0, 0.0]), pad, ([0.0005, 0.0, 0.0], [0.0, 1.0, 0.0]), pad]);
        weld(&[mesh(0, 1), mesh(48, 1)], &mut pool, true);
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let n0 = pool.read(12);
        let n1 = pool.read(48 + 12);
        assert!((n0[0] - h).abs() < 1e-6 && (n0[1] - h).abs() < 1e-6, "{n0:?}");
        assert_eq!(n0, n1);
        // 0.001 apart on an axis: not welded.
        let mut pool = pool_of(&[([0.0; 3], [1.0, 0.0, 0.0]), pad, ([0.0011, 0.0, 0.0], [0.0, 1.0, 0.0]), pad]);
        weld(&[mesh(0, 1), mesh(48, 1)], &mut pool, true);
        assert_eq!(pool.read(12), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn the_last_mesh_starts_no_weld_and_one_row_past_is_read() {
        let mut pool = pool_of(&[([5.0; 3], [1.0, 0.0, 0.0]), ([0.0; 3], [0.0, 0.0, 1.0]), ([0.0; 3], [0.0, 1.0, 0.0]), ([9.0; 3], [0.0; 3])]);
        weld(&[mesh(0, 1), mesh(48, 1)], &mut pool, true);
        assert_eq!(pool.read(24 + 12), [0.0, 0.0, 1.0]);
        // ...but with the meshes the other way round, mesh 1 (now first) reaches mesh 0's row past its
        // last and welds into the padding row's normal.
        let mut pool = pool_of(&[([5.0; 3], [1.0, 0.0, 0.0]), ([0.0; 3], [0.0, 0.0, 1.0]), ([0.0; 3], [0.0, 1.0, 0.0]), ([9.0; 3], [0.0; 3])]);
        weld(&[mesh(48, 1), mesh(0, 1)], &mut pool, true);
        assert_ne!(pool.read(24 + 12), [0.0, 0.0, 1.0]);
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;

    /// A player body over the install: its skins' seams welded, every written normal unit length,
    /// and a second pass changes nothing but rounding.
    #[test]
    fn a_player_body_is_welded() {
        let Some(game) = crate::steam_install() else {
            eprintln!("skipped: no KOTOR II install");
            return;
        };
        let Ok(res) = crate::resources::Resources::new(&game, None, crate::resources::DEFAULT_TEXTURE_PACK) else { return };
        let (Ok(Some(mdl)), Ok(Some(mdx))) = (res.read("pmbam", "mdl"), res.read("pmbam", "mdx")) else {
            eprintln!("skipped: no pmbam");
            return;
        };
        let plain = tsl_formats::mdl::Model::load(&mdl, &mdx).expect("pmbam");
        let mut welded = plain.clone();
        let meshes = weld_model(&mut welded, &mdl, &mdx);
        assert!(meshes > 1, "{meshes} meshes");
        let mut changed = 0;
        for (a, b) in plain.nodes.iter().zip(&welded.nodes) {
            if let (Some(a), Some(b)) = (a.mesh(), b.mesh()) {
                for (p, q) in a.vertex_data.normals.iter().zip(&b.vertex_data.normals) {
                    if p != q {
                        changed += 1;
                        let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt();
                        assert!((len - 1.0).abs() < 1e-4, "{q:?}");
                    }
                }
            }
        }
        assert!(changed > 0, "the seams should move some normals");
        eprintln!("pmbam: {meshes} meshes welded over, {changed} normals changed");
    }
}
