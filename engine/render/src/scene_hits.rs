//! A scene instance as the part tree hit_check's Part::HitCheck walks (gobhits.rs asks it).
//!
//! Part 0 is the Gob's own frame: the instance's base transform taken apart into a position, an
//! orientation and a uniform scale, which Gob::virtual method carries the
//! segment into before its root part (part 1 on) is asked, with its class, fade and sphere tests.
//! Below it each model node is a part with the frame the pose gives it (the Part's position
//! orientation and scale), and each mesh node its geometry: a trimesh, dangly mesh, skin or
//! lightsaber through PartTriMesh::HitCheckGeom (the lightsaber's flags turn it away), a walkmesh
//! (AABB) node through PartAABB::HitCheckGeom; the others have none (return_zero_20). The record's
//! part is the node's index.

use glam::{Mat4, Quat, Vec3};
use tsl_formats::mdl::{MeshKind, Part};

use crate::aur_math::{Q4, V3, box_intersect};
use crate::hit_check::{AabbMesh, AabbNode, Face, HitInfo, Out, PartTree, TriMesh, aabb_hit, trimesh_hit};
use crate::scene::Instance;

/// The mouse's and the follow camera's record: CHitInfo(0, 0xbfffffff, 0), every walkmesh
/// material but 30.
pub const MATERIALS: u32 = 0xbfff_ffff;

fn model_hit_quat(q: Quat) -> Q4 {
    [q.w, q.x, q.y, q.z]
}

pub struct InstanceTree<'a> {
    pub instance: &'a Instance,
    root: (V3, Q4, f32),
}

impl<'a> InstanceTree<'a> {
    pub fn new(instance: &'a Instance, base: Mat4) -> InstanceTree<'a> {
        let (scale, rotation, translation) = base.to_scale_rotation_translation();
        InstanceTree { instance, root: (translation.to_array(), model_hit_quat(rotation), scale.x) }
    }

    fn local(&self, node: usize) -> (V3, Q4, f32) {
        let pose = self.instance.pose.as_ref().unwrap_or(&self.instance.rest);
        match pose.local.get(node) {
            Some(&(p, q)) => (p.to_array(), model_hit_quat(q), pose.scale.get(node).copied().unwrap_or(1.0)),
            None => {
                let n = &self.instance.model.nodes[node];
                (n.position, n.orientation, 1.0)
            }
        }
    }
}

fn faces(list: &[tsl_formats::mdl::Face]) -> Vec<Face> {
    list.iter().map(|f| Face { normal: f.normal, distance: f.distance, material: f.material, corners: f.vertices.map(|v| v as i16) }).collect()
}

impl PartTree for InstanceTree<'_> {
    fn frame(&self, part: usize) -> (V3, Q4, f32) {
        if part == 0 { self.root } else { self.local(part - 1) }
    }

    fn children(&self, part: usize) -> Vec<usize> {
        let nodes = &self.instance.model.nodes;
        if part == 0 {
            return nodes.iter().enumerate().filter(|(_, n)| n.parent.is_none()).map(|(k, _)| k + 1).take(1).collect();
        }
        nodes.get(part - 1).map(|n| n.children.iter().map(|&c| c + 1).collect()).unwrap_or_default()
    }

    fn geometry(&self, part: usize, from: V3, to: &mut V3, info: &mut HitInfo, scale: f32) -> i32 {
        let Some(node_idx) = part.checked_sub(1) else {
            return 0;
        };
        let Some(node) = self.instance.model.nodes.get(node_idx) else {
            return 0;
        };
        let Part::Mesh(mesh) = &node.part else {
            return 0;
        };
        let cache_vec = self.instance.hit_cache.get_or_init(|| {
            (0..self.instance.model.nodes.len()).map(|_| std::cell::OnceCell::new()).collect()
        });
        match &mesh.kind {
            MeshKind::Aabb(tree) => {
                if tree.is_empty() {
                    return 0;
                }
                let cached = cache_vec[node_idx].get_or_init(|| crate::scene::HitMeshCache {
                    faces: faces(&mesh.faces),
                    aabb: tree
                        .iter()
                        .map(|n| AabbNode { min: n.min, max: n.max, first: n.children[0].unwrap_or(usize::MAX), second: n.children[1].unwrap_or(usize::MAX), face: n.face, split: n.split_axis })
                        .collect(),
                });
                let m = AabbMesh { faces: &cached.faces, vertices: &mesh.vertices, nodes: &cached.aabb, root: 0 };
                aabb_hit(&m, from, to, Out::To, info, scale)
            }
            MeshKind::AnimMesh(_) => 0,
            _ => {
                let [min, max] = mesh.bounding_box;
                let count = mesh.vertices.len() as u16 as i16;
                // PartTriMesh::HitCheckGeom's own box test, done first so untouched meshes cost
                // nothing (the same test answers the same).
                if info.sweep == 0 && node.flags & 0x821 != 0x821 && count != 0 {
                    let (lo, hi) = if scale == 1.0 { (min, max) } else { (min.map(|c| (f64::from(scale) * f64::from(c)) as f32), max.map(|c| (f64::from(scale) * f64::from(c)) as f32)) };
                    if !box_intersect(from, *to, lo, hi) {
                        return 0;
                    }
                }
                let cached = cache_vec[node_idx].get_or_init(|| crate::scene::HitMeshCache {
                    faces: faces(&mesh.faces),
                    aabb: Vec::new(),
                });
                let m = TriMesh { skipped: false, flags: node.flags, render: count, min, max, faces: &cached.faces, vertices: &mesh.vertices };
                trimesh_hit(&m, from, to, Out::To, info, scale, [0.0; 3])
            }
        }
    }

    fn name(&self, part: usize) -> u32 {
        part.saturating_sub(1) as u32
    }
}

/// The Gob frame of instance `i` as the scene's frame update places it (scene.rs: an attached
/// instance on its parent's node, its position only for AttachNoOrientation, scaled by its
/// WEAPONSCALE; one out of place at the origin; else its own base).
pub fn gob_base(scene: &crate::scene::Scene, i: usize) -> Option<Mat4> {
    let inst = scene.instances.get(i)?;
    Some(match inst.attach {
        Some((parent, node)) => {
            let hook = *scene.instances.get(parent)?.world.get(node)?;
            if inst.attach_mode == 3 {
                let (_, own, _) = inst.base.to_scale_rotation_translation();
                Mat4::from_rotation_translation(if own.is_finite() { own } else { Quat::IDENTITY }, hook.w_axis.truncate())
            } else if inst.scale != 1.0 {
                hook * Mat4::from_scale(Vec3::splat(inst.scale))
            } else {
                hook
            }
        }
        None if inst.out_of_place => Mat4::IDENTITY,
        None => inst.base,
    })
}

/// : the fade at or under which a Gob is not hit while the record's is set (0.25 in
/// the image; CHitInfo's Reset sets ).
pub const FADE_THRESHOLD: f32 = 0.25;

pub fn gob_geom(inst: &Instance, base: Mat4) -> crate::gob_geom::GobGeom {
    let tree = InstanceTree::new(inst, base);
    let (position, orientation, scale) = tree.root;
    let (centre, radius) = inst.gob.sphere;
    let (centre, radius) = if scale == 1.0 { (centre, radius) } else { (centre * scale, radius * scale) };
    crate::gob_geom::GobGeom {
        model_class: Some(crate::gobhits::class_word(&inst.model)),
        byte_1a9: 0,
        fade_104: inst.gob.material.alpha,
        fade_108: inst.gob.material.fade,
        position,
        orientation,
        sphere_radius: radius,
        sphere_centre: centre.to_array(),
        scale,
    }
}

/// Gob::virtual method on instance `inst` (its Gob frame `base`) with a fresh
/// record (CHitInfo(0, 0xbfffffff, 0): set, so a Gob faded to 0.25 or under is passed over):
/// the model's class 0x100 and the sphere tests, then Part::HitCheck down its root node at the Gob's
/// scale. The first point of the segment on its geometry as posed, and the node it is on.
pub fn instance_hit(inst: &Instance, base: Mat4, from: Vec3, to: Vec3) -> Option<(Vec3, usize)> {
    // Fast conservative world-space bounding-sphere reject BEFORE matrix decomposition,
    // quaternion conjugation, or heap allocations (~99% of `gobs_hit` LOS rays miss here!).
    let (local_c, local_r) = inst.gob.sphere;
    if local_r.is_finite() && local_r >= 0.0 {
        let sx2 = base.x_axis.truncate().length_squared();
        let sy2 = base.y_axis.truncate().length_squared();
        let sz2 = base.z_axis.truncate().length_squared();
        let s_max = sx2.max(sy2).max(sz2).sqrt();
        if s_max.is_finite() {
            let world_c = base.transform_point3(local_c);
            let world_r = local_r * s_max + 0.02;
            let seg = to - from;
            let seg_len2 = seg.length_squared();
            let t = if seg_len2 > 1e-12 {
                ((world_c - from).dot(seg) / seg_len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let closest = from + seg * t;
            if closest.distance_squared(world_c) > world_r * world_r {
                return None;
            }
        }
    }
    let tree = InstanceTree::new(inst, base);
    let (position, orientation, scale) = tree.root;
    let (centre, radius) = if scale == 1.0 { (local_c, local_r) } else { (local_c * scale, local_r * scale) };
    let gob = crate::gob_geom::GobGeom {
        model_class: Some(crate::gobhits::class_word(&inst.model)),
        byte_1a9: 0,
        fade_104: inst.gob.material.alpha,
        fade_108: inst.gob.material.fade,
        position,
        orientation,
        sphere_radius: radius,
        sphere_centre: centre.to_array(),
        scale,
    };
    let root = inst.model.nodes.iter().position(|n| n.parent.is_none()).map(|k| k + 1);
    let mut info = HitInfo::new(0, MATERIALS, 0);
    let mut out = to.to_array();
    if !crate::gob_geom::gob_root_transform(&gob, &tree, root, from.to_array(), to.to_array(), Some(&mut out), &mut info, FADE_THRESHOLD, true) {
        return None;
    }
    Some((Vec3::from(out), info.part as usize))
}
