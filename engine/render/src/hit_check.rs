//! The arithmetic is aur_math's (each store a float). The segment's end moves in to every hit, so
//! a test answers the hit nearest the start; `to` is that end.

use crate::aur_math::{BoxHit, Q4, V3, box_intersect, box_segment, conjugate, rotate, segment_polygon, sub};

#[inline]
fn w(x: f32) -> f64 {
    f64::from(x)
}

#[inline]
fn r(x: f64) -> f32 {
    x as f32
}

/// CHitInfo, the record a ray test is asked with and answers in (0x64 bytes; the fields by their
/// offsets). The handles (`gob`, `part`, `room`) are the caller's ids for what the engine keeps
/// pointers to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitInfo {
    /// : Reset's first argument; set, Scene::virtual method tests the rooms only.
    pub rooms_only: u32,
    /// : the walkmesh materials a face may have to count (bit `1 << material`).
    pub materials: u32,
    /// : the Gobs the test passes over (a CExoArrayList: data, count, capacity; the
    /// hit-check ignore list), cleared by the constructor; Reset clears the count.
    pub field_08: [u32; 3],
    /// : the box sweep: meshes are tested as their boxes grown by the sweep's extent.
    pub sweep: u32,
    /// : what was hit.
    pub kind: u32,
    /// : the hit point.
    pub point: V3,
    /// : the point on the surface (a walkmesh face's, or a mesh's).
    pub surface: V3,
    /// : the hit face's material bit.
    pub material: u32,
    /// : the hit Gob.
    pub gob: u32,
    /// : the hit walkmesh face (-1: none).
    pub face: i32,
    /// : the hit face's normal (a box sweep's axis; a mesh's is left 0).
    pub normal: V3,
    /// : the hit part's name (Part::Name).
    pub part: u32,
    pub field_50: u32,
    pub room: u32,
    /// : set, a box sweep that starts inside a mesh's box (-1) is no hit.
    pub keep_inside: u32,
    pub camera: u8,
    pub byte_5d: u8,
    pub byte_5e: u8,
    /// : set, the rooms are not tested.
    pub skip_rooms: u8,
    /// : set, effects (class bit 1) are tested too.
    pub effects: u8,
}

impl HitInfo {
    pub fn new(rooms_only: u32, materials: u32, sweep: u32) -> HitInfo {
        let mut h = HitInfo {
            rooms_only: 0,
            materials: 0,
            field_08: [0; 3],
            sweep: 0,
            kind: 0,
            point: [0.0; 3],
            surface: [0.0; 3],
            material: 0,
            gob: 0,
            face: 0,
            normal: [0.0; 3],
            part: 0,
            field_50: 0,
            room: 0,
            keep_inside: 0,
            camera: 0,
            byte_5d: 0,
            byte_5e: 0,
            skip_rooms: 0,
            effects: 0,
        };
        h.reset(rooms_only, materials, sweep);
        h
    }

    pub fn reset(&mut self, rooms_only: u32, materials: u32, sweep: u32) {
        self.rooms_only = rooms_only;
        self.materials = materials;
        self.sweep = sweep;
        self.field_08[1] = 0;
        self.keep_inside = 0;
        self.camera = 0;
        self.byte_5d = 1;
        self.byte_5e = 0;
        self.skip_rooms = 0;
        self.effects = 0;
        self.clear_output();
    }

    /// CHitInfo::ClearOutput: nothing hit (the Gob let go, the face -1, the points
    /// normal, material, part and rooms cleared).
    pub fn clear_output(&mut self) {
        self.kind = 0;
        self.gob = 0;
        self.material = 0;
        self.normal = [0.0; 3];
        self.part = 0;
        self.face = -1;
        self.point = [0.0; 3];
        self.surface = [0.0; 3];
        self.field_50 = 0;
        self.room = 0;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub normal: V3,
    pub distance: f32,
    pub material: u32,
    pub corners: [i16; 3],
}

/// What PartTriMesh::HitCheckGeom reads of its part and node.
#[derive(Clone, Copy, Debug)]
pub struct TriMesh<'a> {
    /// The part's virtual method answered nonzero.
    pub skipped: bool,
    /// The node's type flags (+0): a lightsaber's (0x821 all set) is never hit.
    pub flags: u16,
    /// (a word): the trimesh header's vertex count (0: not hit either). The field keeps its old name; it
    /// is not the render byte, so a mesh that is not drawn is still hit.
    pub render: i16,
    pub min: V3,
    pub max: V3,
    pub faces: &'a [Face],
    pub vertices: &'a [V3],
}

/// Where a geometry test also writes the hit point.
#[derive(Debug)]
pub enum Out<'a> {
    /// A null pointer.
    None,
    /// The segment's end itself (Part::HitCheck passes the same pointer).
    To,
    Other(&'a mut V3),
}

impl Out<'_> {
    fn read(&self, to: V3) -> Option<V3> {
        match self {
            Out::None => None,
            Out::To => Some(to),
            Out::Other(p) => Some(**p),
        }
    }

    fn write(&mut self, to: &mut V3, value: V3) {
        match self {
            Out::None => {}
            Out::To => *to = value,
            Out::Other(p) => **p = value,
        }
    }
}

fn corner(vertices: &[V3], index: i16) -> Option<V3> {
    usize::try_from(index).ok().and_then(|i| vertices.get(i)).copied()
}

pub fn trimesh_hit(mesh: &TriMesh, from: V3, to: &mut V3, mut out: Out, info: &mut HitInfo, scale: f32, extent: V3) -> i32 {
    if mesh.skipped || mesh.flags & 0x821 == 0x821 || mesh.render == 0 {
        return 0;
    }
    if info.sweep != 0 {
        let saved = *to;
        let (lo, hi) = if scale == 1.0 {
            (sub(mesh.min, extent), [r(w(extent[0]) + w(mesh.max[0])), r(w(extent[1]) + w(mesh.max[1])), r(w(extent[2]) + w(mesh.max[2]))])
        } else {
            let smax = mesh.max.map(|c| r(w(scale) * w(c)));
            let smin = mesh.min.map(|c| r(w(scale) * w(c)));
            (sub(smin, extent), [r(w(extent[0]) + w(smax[0])), r(w(extent[1]) + w(smax[1])), r(w(extent[2]) + w(smax[2]))])
        };
        let hit = box_segment(from, *to, lo, hi);
        let code = match hit {
            BoxHit::Miss => return 0,
            BoxHit::Inside => {
                if info.keep_inside == 0 {
                    info.clear_output();
                } else {
                    *to = saved;
                }
                -1
            }
            BoxHit::Face(n, p) => {
                out.write(to, p);
                info.clear_output();
                let k = ((n - 1) / 2) as usize;
                info.normal[k] = if (n - 1) % 2 == 0 { -1.0 } else { 1.0 };
                n as i32
            }
        };
        if let Some(p) = out.read(*to) {
            info.point = p;
        }
        return code;
    }
    let touches = if scale == 1.0 {
        box_intersect(from, *to, mesh.min, mesh.max)
    } else {
        box_intersect(from, *to, mesh.min.map(|c| r(w(scale) * w(c))), mesh.max.map(|c| r(w(scale) * w(c))))
    };
    if !touches {
        return 0;
    }
    let mut hit = 0;
    for face in mesh.faces {
        let Some(mut corners) = face.corners.iter().map(|&i| corner(mesh.vertices, i)).collect::<Option<Vec<V3>>>() else {
            continue;
        };
        if scale != 1.0 {
            for c in corners.iter_mut() {
                *c = c.map(|x| r(w(x) * w(scale)));
            }
        }
        if let Some(p) = segment_polygon(&corners, face.normal, face.distance, from, *to) {
            *to = p;
            hit = 1;
        }
    }
    if hit != 0 && !matches!(out, Out::None) {
        info.clear_output();
        info.normal = [0.0; 3];
        info.point = *to;
        info.surface = *to;
        let end = *to;
        out.write(to, end);
    }
    hit
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AabbNode {
    pub min: V3,
    pub max: V3,
    pub first: usize,
    pub second: usize,
    pub face: i32,
    pub split: u32,
}

/// What PartAABB::HitCheckGeom reads: the walkmesh's faces and vertices (as the trimesh node
/// holds them) and its tree, `root` its first node.
#[derive(Clone, Copy, Debug)]
pub struct AabbMesh<'a> {
    pub faces: &'a [Face],
    pub vertices: &'a [V3],
    pub nodes: &'a [AabbNode],
    pub root: usize,
}

/// The direction bits PartAABB::HitCheckGeom sets: per axis the bit of the side
/// the segment runs to (3, 4, 5 when `to` isn't past `from` on x, y, z; else 0, 1, 2).
pub fn direction_bits(from: V3, to: V3) -> u32 {
    let x = if to[0] <= from[0] || to[0].is_nan() || from[0].is_nan() { 3 } else { 0 };
    let y = if to[1] <= from[1] || to[1].is_nan() || from[1].is_nan() { 4 } else { 1 };
    let z = if to[2] <= from[2] || to[2].is_nan() || from[2].is_nan() { 5 } else { 2 };
    (1 << z) | (1 << y) | (1 << x)
}

pub fn aabb_walk(mesh: &AabbMesh, node: usize, from: V3, to: &mut V3, scale: f32, info: &mut HitInfo, bits: u32) -> i32 {
    let Some(n) = mesh.nodes.get(node).copied() else {
        return 0;
    };
    let touches = if scale == 1.0 {
        box_intersect(from, *to, n.min, n.max)
    } else {
        let hi = n.max.map(|c| r(w(scale) * w(c)));
        let lo = n.min.map(|c| r(w(scale) * w(c)));
        box_intersect(from, *to, lo, hi)
    };
    if !touches {
        return 0;
    }
    if n.face == -1 {
        let (a, b) = if bits & n.split == 0 { (n.second, n.first) } else { (n.first, n.second) };
        let one = aabb_walk(mesh, a, from, to, scale, info, bits);
        let two = aabb_walk(mesh, b, from, to, scale, info, bits);
        return two.wrapping_add(one);
    }
    let Some(face) = usize::try_from(n.face).ok().and_then(|i| mesh.faces.get(i)) else {
        return 0;
    };
    let bit = 1u32 << (face.material & 0x1f);
    if bit & info.materials == 0 {
        return 0;
    }
    let Some(corners) = face.corners.iter().map(|&i| corner(mesh.vertices, i)).collect::<Option<Vec<V3>>>() else {
        return 0;
    };
    match segment_polygon(&corners, face.normal, face.distance, from, *to) {
        Some(p) => {
            *to = p;
            info.clear_output();
            info.normal = face.normal;
            info.material = bit;
            info.face = n.face;
            info.surface = p;
            info.point = p;
            1
        }
        None => 0,
    }
}

pub fn aabb_hit(mesh: &AabbMesh, from: V3, to: &mut V3, mut out: Out, info: &mut HitInfo, scale: f32) -> i32 {
    let bits = direction_bits(from, *to);
    let n = aabb_walk(mesh, mesh.root, from, to, scale, info, bits);
    if n != 0 {
        let end = *to;
        out.write(to, end);
    }
    n
}

/// A Gob's (or a room's) part tree as Part::HitCheck walks it.
pub trait PartTree {
    fn frame(&self, part: usize) -> (V3, Q4, f32);
    fn children(&self, part: usize) -> Vec<usize>;
    /// virtual method, the part's own geometry, with the segment in its frame (`to` is also the
    /// out point).
    fn geometry(&self, part: usize, from: V3, to: &mut V3, info: &mut HitInfo, scale: f32) -> i32;
    /// virtual method, Part::Name: what the record keeps of a hit part.
    fn name(&self, part: usize) -> u32;
}

/// The scale is the caller's times the part's (a float). The segment goes into the part's frame:
/// less the position (times the scale, unless it is exactly 1), turned back by the orientation's
/// conjugate. The part's geometry is tried (its hit counts unless it is a sweep's -1 with
/// set; the record keeps the part's name), then each child in turn with the segment as it stands.
/// After any hit the end comes back out (turned, plus the position, scaled unless 1), the
/// record's normal turns with it, and the record's point and the out point take the end. Answers
/// the part that was hit last (the nearest).
#[allow(clippy::too_many_arguments)]
pub fn part_hit_check<T: PartTree + ?Sized>(tree: &T, part: usize, from: V3, to: V3, out: Option<&mut V3>, info: &mut HitInfo, scale: f32, snap: bool) -> Option<usize> {
    let (position, orientation, own) = tree.frame(part);
    let s = r(w(scale) * w(own));
    let back = conjugate(orientation);
    let moved = |p: V3| -> V3 {
        if s == 1.0 {
            sub(p, position)
        } else {
            [r(w(p[0]) - w(s) * w(position[0])), r(w(p[1]) - w(s) * w(position[1])), r(w(p[2]) - w(s) * w(position[2]))]
        }
    };
    let from = rotate(back, moved(from), snap);
    let mut to = rotate(back, moved(to), snap);
    let mut hit = None;
    let geometry = tree.geometry(part, from, &mut to, info, s);
    if geometry != 0 && (info.keep_inside == 0 || geometry != -1) {
        info.part = tree.name(part);
        hit = Some(part);
    }
    for child in tree.children(part) {
        let end = to;
        if let Some(h) = part_hit_check(tree, child, from, end, Some(&mut to), info, s, snap) {
            hit = Some(h);
        }
    }
    if hit.is_some() {
        let turned = rotate(orientation, to, snap);
        let point = if s == 1.0 {
            [r(w(turned[0]) + w(position[0])), r(w(turned[1]) + w(position[1])), r(w(turned[2]) + w(position[2]))]
        } else {
            [r(w(s) * w(position[0]) + w(turned[0])), r(w(s) * w(position[1]) + w(turned[1])), r(w(s) * w(position[2]) + w(turned[2]))]
        };
        info.normal = rotate(orientation, info.normal, snap);
        info.point = point;
        if let Some(o) = out {
            *o = point;
        }
    }
    hit
}

/// : passed over when its is set or its
/// model's class has the tile bit (2).
pub fn passed_over(class: u16, hidden: bool) -> bool {
    hidden || class & 2 != 0
}

pub fn gob_tested(class: Option<u16>, hidden: bool, info: &HitInfo) -> bool {
    let Some(c) = class else {
        return true;
    };
    if !((c & 1 == 0 || info.effects != 0) && !passed_over(c, hidden)) || c & 0x80 != 0 {
        return false;
    }
    if info.camera != 0 && (c & 4 != 0 || c & 0x10 != 0 || (c & 0x20 != 0 && c & 0x400 == 0)) {
        return false;
    }
    true
}

pub trait GobList {
    fn count(&self) -> usize;
    fn class(&self, gob: usize) -> Option<u16>;
    /// Gob.
    fn hidden(&self, gob: usize) -> bool;
    /// virtual method (Gob::virtual method, the Gob's own hit check: from and to by value, the out
    /// point, the record).
    fn hit_check(&self, gob: usize, from: V3, to: V3, out: &mut V3, info: &mut HitInfo) -> u32;
}

/// : every Gob in the
/// list's order that [`gob_tested`] lets through and the record's ignore list (`ignore`, the
/// CExoArrayList : CExoArrayList::Count) doesn't hold is asked with the segment as it
/// stands, a hit moving its end in; the answer is the last nonzero Gob answer, and the out point
/// takes the end when there is one.
pub fn gobs_hit<G: GobList + ?Sized>(gobs: &G, from: V3, to: V3, out: Option<&mut V3>, info: &mut HitInfo, ignore: &[usize]) -> u32 {
    let mut to = to;
    let mut answer = 0;
    for gob in 0..gobs.count() {
        if !gob_tested(gobs.class(gob), gobs.hidden(gob), info) || ignore.contains(&gob) {
            continue;
        }
        let end = to;
        let a = gobs.hit_check(gob, from, end, &mut to, info);
        if a != 0 {
            answer = a;
        }
    }
    if answer != 0
        && let Some(o) = out
    {
        *o = to;
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad() -> (Vec<Face>, Vec<V3>) {
        // Two triangles making the unit square at z = 0, facing +Z.
        let vertices = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let face = |a: i16, b: i16, c: i16| Face { normal: [0.0, 0.0, 1.0], distance: 0.0, material: 3, corners: [a, b, c] };
        (vec![face(0, 1, 2), face(0, 2, 3)], vertices)
    }

    fn mesh<'a>(faces: &'a [Face], vertices: &'a [V3]) -> TriMesh<'a> {
        TriMesh { skipped: false, flags: 0x21, render: 1, min: [0.0, 0.0, 0.0], max: [1.0, 1.0, 0.0], faces, vertices }
    }

    #[test]
    fn the_constructor_and_clear_output() {
        let h = HitInfo::new(0, 0xbfff_ffff, 0);
        assert_eq!((h.materials, h.face, h.byte_5d, h.kind), (0xbfff_ffff, -1, 1, 0));
    }

    #[test]
    fn a_mesh_is_hit_from_above_and_the_record_takes_the_point() {
        let (faces, vertices) = quad();
        let m = mesh(&faces, &vertices);
        let mut info = HitInfo::new(0, 0xffff_ffff, 0);
        let mut to = [0.25, 0.75, -1.0];
        assert_eq!(trimesh_hit(&m, [0.25, 0.75, 1.0], &mut to, Out::To, &mut info, 1.0, [0.0; 3]), 1);
        assert_eq!(to, [0.25, 0.75, 0.0]);
        assert_eq!((info.point, info.surface, info.normal), ([0.25, 0.75, 0.0], [0.25, 0.75, 0.0], [0.0; 3]));
        // A lightsaber's node, an unrendered one: never.
        let mut to = [0.25, 0.75, -1.0];
        assert_eq!(trimesh_hit(&TriMesh { flags: 0x821, ..m }, [0.25, 0.75, 1.0], &mut to, Out::To, &mut info, 1.0, [0.0; 3]), 0);
        assert_eq!(trimesh_hit(&TriMesh { render: 0, ..m }, [0.25, 0.75, 1.0], &mut to, Out::To, &mut info, 1.0, [0.0; 3]), 0);
    }

    #[test]
    fn a_box_sweep_answers_the_face_and_its_axis() {
        let (faces, vertices) = quad();
        let m = TriMesh { max: [1.0, 1.0, 0.5], ..mesh(&faces, &vertices) };
        let mut info = HitInfo::new(0, 0, 1);
        let mut to = [0.5, 0.5, -1.0];
        assert_eq!(trimesh_hit(&m, [0.5, 0.5, 2.0], &mut to, Out::To, &mut info, 1.0, [0.0; 3]), 6);
        assert_eq!((to, info.normal, info.point), ([0.5, 0.5, 0.5], [0.0, 0.0, 1.0], [0.5, 0.5, 0.5]));
        // Starting inside: -1, which Part::HitCheck counts unless is set.
        let mut to = [0.5, 0.5, -1.0];
        assert_eq!(trimesh_hit(&m, [0.5, 0.5, 0.25], &mut to, Out::To, &mut info, 1.0, [0.0; 3]), -1);
    }

    struct Two<'a> {
        mesh: TriMesh<'a>,
    }

    impl PartTree for Two<'_> {
        fn frame(&self, part: usize) -> (V3, Q4, f32) {
            match part {
                // The root standalone 2 up, its child turned 90 degrees about Z.
                0 => ([0.0, 0.0, 2.0], [1.0, 0.0, 0.0, 0.0], 1.0),
                _ => ([0.0, 0.0, 0.0], [std::f32::consts::FRAC_1_SQRT_2, 0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2], 1.0),
            }
        }

        fn children(&self, part: usize) -> Vec<usize> {
            if part == 0 { vec![1] } else { Vec::new() }
        }

        fn geometry(&self, part: usize, from: V3, to: &mut V3, info: &mut HitInfo, scale: f32) -> i32 {
            if part == 1 { trimesh_hit(&self.mesh, from, to, Out::To, info, scale, [0.0; 3]) } else { 0 }
        }

        fn name(&self, part: usize) -> u32 {
            100 + part as u32
        }
    }

    #[test]
    fn a_part_tree_carries_the_segment_in_and_the_hit_out() {
        let (faces, vertices) = quad();
        let tree = Two { mesh: mesh(&faces, &vertices) };
        let mut info = HitInfo::new(0, 0xffff_ffff, 0);
        let mut out = [9.0; 3];
        // The child's square, turned 90 degrees, covers x in [-1, 0], y in [0, 1] at z = 2.
        let hit = part_hit_check(&tree, 0, [-0.5, 0.5, 5.0], [-0.5, 0.5, -5.0], Some(&mut out), &mut info, 1.0, true);
        assert_eq!(hit, Some(1));
        assert_eq!(info.part, 101);
        assert!((out[0] + 0.5).abs() < 1e-6 && (out[1] - 0.5).abs() < 1e-6 && out[2] == 2.0, "{out:?}");
        assert_eq!(info.point, out);
        // Beside it: nothing, the out point untouched.
        let mut out = [9.0; 3];
        assert_eq!(part_hit_check(&tree, 0, [0.5, 0.5, 5.0], [0.5, 0.5, -5.0], Some(&mut out), &mut info, 1.0, true), None);
        assert_eq!(out, [9.0; 3]);
    }
}
