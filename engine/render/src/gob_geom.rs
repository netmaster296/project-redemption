// The negated compares are the game's: a NaN takes the branch the x87 flags send it down.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::aur_math::{Q4, V3, add, conjugate, max_corner, min_corner, rotate, scale, segment_point_within, sub};
use crate::hit_check::{HitInfo, PartTree, part_hit_check};

#[inline]
fn w(x: f32) -> f64 {
    f64::from(x)
}

#[inline]
fn r(x: f64) -> f32 {
    x as f32
}

/// What the hit checks read of a Gob.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GobGeom {
    pub model_class: Option<u16>,
    /// : with the record's set, a Gob whose byte is set is passed over.
    pub byte_1a9: u8,
    pub fade_104: f32,
    pub fade_108: f32,
    pub position: V3,
    pub orientation: Q4,
    pub sphere_radius: f32,
    pub sphere_centre: V3,
    pub scale: f32,
}

#[allow(clippy::too_many_arguments)]
pub fn hit_check<T: PartTree + ?Sized>(gob: &GobGeom, tree: &T, part: Option<usize>, part_scale: f32, from: V3, to: V3, out: Option<&mut V3>, info: &mut HitInfo, threshold: f32, snap: bool) -> bool {
    let Some(class) = gob.model_class else {
        return false;
    };
    if class & 0x100 != 0 {
        return false;
    }
    if info.byte_5e != 0 && gob.byte_1a9 != 0 {
        return false;
    }
    if info.byte_5d != 0 {
        let fade = if class & 8 != 0 { gob.fade_108 } else { gob.fade_104 };
        if fade <= threshold {
            return false;
        }
    }
    let back = conjugate(gob.orientation);
    let from = rotate(back, sub(from, gob.position), snap);
    let back = conjugate(gob.orientation);
    let mut to = rotate(back, sub(to, gob.position), snap);
    if !segment_point_within(from, to, gob.sphere_centre, gob.sphere_radius) {
        return false;
    }
    let mut hit = false;
    if let Some(p) = part {
        let end = to;
        if part_hit_check(tree, p, from, end, Some(&mut to), info, part_scale, snap).is_some() {
            hit = true;
        }
    }
    if hit {
        let point = add(gob.position, rotate(gob.orientation, to, snap));
        info.point = point;
        info.normal = rotate(gob.orientation, info.normal, snap);
        if let Some(o) = out {
            *o = point;
        }
    }
    hit
}

#[allow(clippy::too_many_arguments)]
pub fn gob_root_transform<T: PartTree + ?Sized>(gob: &GobGeom, tree: &T, root: Option<usize>, from: V3, to: V3, out: Option<&mut V3>, info: &mut HitInfo, threshold: f32, snap: bool) -> bool {
    hit_check(gob, tree, root, gob.scale, from, to, out, info, threshold, snap)
}

#[allow(clippy::too_many_arguments)]
pub fn gob_part_transform<T: PartTree + ?Sized>(gob: &GobGeom, tree: &T, part: Option<usize>, from: V3, to: V3, out: Option<&mut V3>, info: &mut HitInfo, threshold: f32, snap: bool) -> bool {
    hit_check(gob, tree, part, 1.0, from, to, out, info, threshold, snap)
}

#[allow(clippy::too_many_arguments)]
pub fn dialog_refresh_view<T: PartTree + ?Sized>(gob: &GobGeom, tree: &T, root: Option<usize>, from: V3, to: V3, out: Option<&mut V3>, statics: &mut HitInfo, threshold: f32, snap: bool) -> bool {
    gob_root_transform(gob, tree, root, from, to, out, statics, threshold, snap)
}

// ---------------------------------------------------------------------------------------------
// The bounding box.

/// What Part::GetMinimumBoundingBox reads of a part tree.
pub trait BoundsTree {
    fn scale(&self, part: usize) -> f32;
    fn children(&self, part: usize) -> Vec<usize>;
    fn mesh(&self, part: usize) -> Option<((V3, Q4), (V3, Q4))>;
    /// The node's faces' corners.
    fn faces(&self, part: usize) -> Vec<[i16; 3]>;
    /// The vertex pool's point index (the model's pool locked, pool + node + index ×
    /// node ).
    fn vertex(&self, part: usize, index: i16) -> V3;
}

pub fn minimum_bounding_box<T: BoundsTree + ?Sized>(tree: &T, part: usize, min: &mut V3, max: &mut V3, part_scale: f32, snap: bool) {
    let s = r(w(tree.scale(part)) * w(part_scale));
    if let Some(((position, orientation), (gob_position, gob_orientation))) = tree.mesh(part) {
        for face in tree.faces(part) {
            for corner in face {
                let v = scale(s, tree.vertex(part, corner));
                let v = add(position, rotate(orientation, v, snap));
                let v = rotate(conjugate(gob_orientation), sub(v, gob_position), snap);
                *min = min_corner(*min, v);
                *max = max_corner(*max, v);
            }
        }
    }
    for child in tree.children(part) {
        minimum_bounding_box(tree, child, min, max, s, snap);
    }
}

/// 10000.0: the box Gob::virtual method starts from, inside out.
pub const BOX_START: f32 = 10_000.0;

pub fn gob_bounding_box<T: BoundsTree + ?Sized>(tree: &T, root: usize, gob_scale: f32, snap: bool) -> (V3, V3) {
    let mut min = [BOX_START; 3];
    let mut max = [-BOX_START; 3];
    minimum_bounding_box(tree, root, &mut min, &mut max, gob_scale, snap);
    (min, max)
}

pub fn gob_compute_bounds<T: BoundsTree + ?Sized>(tree: &T, root: usize, gob_scale: f32, snap: bool) -> (V3, V3) {
    gob_bounding_box(tree, root, gob_scale, snap)
}

pub fn gob_expand_sphere(sphere: impl FnOnce() -> (V3, f32)) -> (V3, f32) {
    sphere()
}

// ---------------------------------------------------------------------------------------------
// The named parts and their poses.

/// What the pose virtuals read and write of a Gob's part tree.
pub trait PoseTree {
    /// the root part.
    fn root(&self) -> Option<usize>;
    fn children(&self, part: usize) -> Vec<usize>;
    /// `_stricmp(name) == 0` (the node's name from its model's name table
    /// the CRT's "C" locale folds ASCII letters only).
    fn name_is(&self, part: usize, name: &[u8]) -> bool;
    /// +8 and.
    fn local(&self, part: usize) -> (V3, Q4);
    /// +8.. written.
    fn set_local(&mut self, part: usize, position: V3, orientation: Q4);
    /// = 1.
    fn set_still(&mut self, part: usize);
    fn world(&self, part: usize) -> (V3, Q4);
}

/// : the part, or the first in its subtree (children in order
/// depth first) whose node's name is `name`; none for no part or no name.
pub fn find_part<T: PoseTree + ?Sized>(tree: &T, part: Option<usize>, name: Option<&[u8]>) -> Option<usize> {
    let (part, name) = (part?, name?);
    if tree.name_is(part, name) {
        return Some(part);
    }
    tree.children(part).into_iter().find_map(|c| find_part(tree, Some(c), Some(name)))
}

pub fn named_part<T: PoseTree + ?Sized>(tree: &T, name: &[u8]) -> Option<usize> {
    if b"root".eq_ignore_ascii_case(name) {
        return tree.root();
    }
    find_part(tree, tree.root(), Some(name))
}

pub fn pose_set_local<T: PoseTree + ?Sized>(tree: &mut T, name: &[u8], position: V3, orientation: Q4, snap: bool) -> bool {
    let Some(part) = named_part(tree, name) else {
        return false;
    };
    tree.set_local(part, [0.0; 3], [1.0, 0.0, 0.0, 0.0]);
    let (world_position, world_orientation) = tree.world(part);
    let local_position = rotate(conjugate(world_orientation), sub(position, world_position), snap);
    let inverse = conjugate(world_orientation);
    let product = crate::particles::x87::turn_by(inverse, orientation);
    let local_orientation = crate::behaviors::normalized(product);
    tree.set_local(part, local_position, local_orientation);
    tree.set_still(part);
    true
}

pub fn pose_get_local<T: PoseTree + ?Sized>(tree: &T, name: &[u8]) -> Option<(V3, Q4)> {
    named_part(tree, name).map(|part| tree.world(part))
}

pub fn pose_set_world<T: PoseTree + ?Sized>(tree: &mut T, name: &[u8], position: V3, orientation: Q4) -> bool {
    let Some(part) = named_part(tree, name) else {
        return false;
    };
    tree.set_local(part, position, orientation);
    tree.set_still(part);
    true
}

pub fn pose_get_world<T: PoseTree + ?Sized>(tree: &T, name: &[u8]) -> Option<(V3, Q4)> {
    named_part(tree, name).map(|part| tree.local(part))
}

/// The part virtual method looks for.
pub const CUTSCENE_DUMMY: &[u8] = b"cutscenedummy";

pub fn pose_root_position<T: PoseTree + ?Sized>(tree: &T) -> V3 {
    match find_part(tree, tree.root(), Some(CUTSCENE_DUMMY)) {
        Some(part) => tree.world(part).0,
        None => [0.0; 3],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hit_check::{Face, Out, TriMesh, trimesh_hit};

    struct One {
        faces: Vec<Face>,
        vertices: Vec<V3>,
    }

    impl PartTree for One {
        fn frame(&self, _part: usize) -> (V3, Q4, f32) {
            ([0.0; 3], [1.0, 0.0, 0.0, 0.0], 1.0)
        }
        fn children(&self, _part: usize) -> Vec<usize> {
            Vec::new()
        }
        fn geometry(&self, _part: usize, from: V3, to: &mut V3, info: &mut HitInfo, scale: f32) -> i32 {
            let m = TriMesh { skipped: false, flags: 0x21, render: 1, min: [0.0, 0.0, 0.0], max: [1.0, 1.0, 0.0], faces: &self.faces, vertices: &self.vertices };
            trimesh_hit(&m, from, to, Out::To, info, scale, [0.0; 3])
        }
        fn name(&self, part: usize) -> u32 {
            part as u32
        }
    }

    fn square() -> One {
        let vertices = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let face = |a: i16, b: i16, c: i16| Face { normal: [0.0, 0.0, 1.0], distance: 0.0, material: 3, corners: [a, b, c] };
        One { faces: vec![face(0, 1, 2), face(0, 2, 3)], vertices }
    }

    fn gob() -> GobGeom {
        GobGeom { model_class: Some(0), byte_1a9: 0, fade_104: 1.0, fade_108: 1.0, position: [10.0, 0.0, 0.0], orientation: [1.0, 0.0, 0.0, 0.0], sphere_radius: 5.0, sphere_centre: [0.5, 0.5, 0.0], scale: 1.0 }
    }

    #[test]
    fn a_gob_is_hit_in_its_frame_and_the_point_comes_back_out() {
        let tree = square();
        let mut info = HitInfo::new(0, 0xffff_ffff, 0);
        let mut out = [0.0; 3];
        assert!(gob_root_transform(&gob(), &tree, Some(0), [10.5, 0.5, 2.0], [10.5, 0.5, -2.0], Some(&mut out), &mut info, 0.0, true));
        assert_eq!(out, [10.5, 0.5, 0.0]);
        assert_eq!(info.point, out);
    }

    #[test]
    fn the_gates_before_the_frame() {
        let tree = square();
        let mut info = HitInfo::new(0, 0xffff_ffff, 0);
        let (a, b) = ([10.5, 0.5, 2.0], [10.5, 0.5, -2.0]);
        // No model, class 0x100.
        assert!(!gob_root_transform(&GobGeom { model_class: None, ..gob() }, &tree, Some(0), a, b, None, &mut info, 0.0, true));
        assert!(!gob_root_transform(&GobGeom { model_class: Some(0x100), ..gob() }, &tree, Some(0), a, b, None, &mut info, 0.0, true));
        // The fade at the threshold: not hit; just above: hit. A NaN fade goes on.
        info.byte_5d = 1;
        assert!(!gob_root_transform(&GobGeom { fade_104: 0.5, ..gob() }, &tree, Some(0), a, b, None, &mut info, 0.5, true));
        assert!(gob_root_transform(&GobGeom { fade_104: 0.500_000_06, ..gob() }, &tree, Some(0), a, b, None, &mut info, 0.5, true));
        assert!(gob_root_transform(&GobGeom { fade_104: f32::NAN, ..gob() }, &tree, Some(0), a, b, None, &mut info, 0.5, true));
        // Class 8 tests.
        assert!(!gob_root_transform(&GobGeom { model_class: Some(8), fade_108: 0.25, ..gob() }, &tree, Some(0), a, b, None, &mut info, 0.5, true));
        info.byte_5e = 1;
        assert!(!gob_root_transform(&GobGeom { byte_1a9: 1, ..gob() }, &tree, Some(0), a, b, None, &mut info, 0.0, true));
        // Outside the sphere.
        info.byte_5e = 0;
        assert!(!gob_root_transform(&GobGeom { sphere_radius: 0.1, sphere_centre: [5.0, 5.0, 5.0], ..gob() }, &tree, Some(0), a, b, None, &mut info, 0.0, true));
    }

    struct Bounds;

    impl BoundsTree for Bounds {
        fn scale(&self, _part: usize) -> f32 {
            2.0
        }
        fn children(&self, part: usize) -> Vec<usize> {
            if part == 0 { vec![1] } else { Vec::new() }
        }
        fn mesh(&self, part: usize) -> Option<((V3, Q4), (V3, Q4))> {
            (part == 1).then_some((([1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]), ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0])))
        }
        fn faces(&self, _part: usize) -> Vec<[i16; 3]> {
            vec![[0, 1, 2]]
        }
        fn vertex(&self, _part: usize, index: i16) -> V3 {
            [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.5]][index as usize]
        }
    }

    #[test]
    fn the_box_scales_and_moves_the_vertices() {
        // The child's scale is the root's 2 times its own 2: 4.
        let (min, max) = gob_bounding_box(&Bounds, 0, 1.0, true);
        assert_eq!(min, [1.0, 0.0, 0.0]);
        assert_eq!(max, [5.0, 4.0, 2.0]);
    }

    struct Poses {
        names: Vec<&'static str>,
        children: Vec<Vec<usize>>,
        local: Vec<(V3, Q4)>,
        still: Vec<bool>,
        parent_offset: V3,
    }

    impl PoseTree for Poses {
        fn root(&self) -> Option<usize> {
            Some(0)
        }
        fn children(&self, part: usize) -> Vec<usize> {
            self.children[part].clone()
        }
        fn name_is(&self, part: usize, name: &[u8]) -> bool {
            self.names[part].as_bytes().eq_ignore_ascii_case(name)
        }
        fn local(&self, part: usize) -> (V3, Q4) {
            self.local[part]
        }
        fn set_local(&mut self, part: usize, position: V3, orientation: Q4) {
            self.local[part] = (position, orientation);
        }
        fn set_still(&mut self, part: usize) {
            self.still[part] = true;
        }
        fn world(&self, part: usize) -> (V3, Q4) {
            let (p, q) = self.local[part];
            (add(p, self.parent_offset), q)
        }
    }

    #[test]
    fn named_parts_and_their_poses() {
        let mut t = Poses {
            names: vec!["rootdummy", "torso_g", "CutsceneDummy"],
            children: vec![vec![1, 2], vec![], vec![]],
            local: vec![([0.0; 3], [1.0, 0.0, 0.0, 0.0]); 3],
            still: vec![false; 3],
            parent_offset: [0.0, 0.0, 1.0],
        };
        assert_eq!(named_part(&t, b"ROOT"), Some(0));
        assert_eq!(named_part(&t, b"Torso_G"), Some(1));
        assert_eq!(named_part(&t, b"nothing"), None);
        assert_eq!(find_part(&t, Some(0), None), None);
        assert_eq!(pose_root_position(&t), [0.0, 0.0, 1.0]);
        // Posing torso_g at (3, 0, 1) in the world: its local position (3, 0, 0). the game's inverse is
        // the conjugate with w times -1.0, so the identity wanted comes out as (-1, 0, 0, 0): the same turn.
        assert!(pose_set_local(&mut t, b"torso_g", [3.0, 0.0, 1.0], [1.0, 0.0, 0.0, 0.0], true));
        assert_eq!(t.local[1], ([3.0, 0.0, 0.0], [-1.0, 0.0, 0.0, 0.0]));
        assert!(t.still[1]);
        assert_eq!(pose_get_local(&t, b"torso_g"), Some(([3.0, 0.0, 1.0], [-1.0, 0.0, 0.0, 0.0])));
        assert!(pose_set_world(&mut t, b"cutscenedummy", [1.0, 2.0, 3.0], [0.0, 1.0, 0.0, 0.0]));
        assert_eq!(pose_get_world(&t, b"cutscenedummy"), Some(([1.0, 2.0, 3.0], [0.0, 1.0, 0.0, 0.0])));
        assert!(!pose_set_world(&mut t, b"missing", [0.0; 3], [1.0, 0.0, 0.0, 0.0]));
    }
}
