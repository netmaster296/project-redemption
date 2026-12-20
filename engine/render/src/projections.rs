//! - `PartSkin::Project` as a fact: [`SKIN_PROJECT_ENABLED`]
//! - the part colour state of a beaming part: [`BEAM_COLOUR`].
//!
//! Everything works in the space of one part, as the engine does ( moves the light and the
//! plane into each part's space with before it calls the part's dispatch table ).
//!
//! The volume the engine builds is not a closed prism of the lit triangles. For each silhouette edge
//! (an edge of a face that faces the light whose neighbour across it does not) it makes four
//! triangles: the edge joined to a point A (the near cap: times the direction of
//! the light to the part's origin; the global is never written, so A is the part's origin), the
//! edge's two vertices and the same pushed away from the light to `reach` (the side), and the far
//! pair joined to a point B (the far cap: the light plus `reach` times that direction). the engine
//! draws one `GL_TRIANGLE_STRIP` of six indices per edge, alternating their order so that the
//! joins between edges are degenerate triangles.

use tsl_formats::mdl::Face;

pub type V3 = [f32; 3];

pub const SKIN_PROJECT_ENABLED: bool = false;

/// the scale of the near cap point A (read at and, never
/// written).
pub const NEAR_CAP_SCALE: f32 = 0.0;

pub const BEAM_COLOUR: [f32; 4] = [1.0, 1.0, 1.0, 0.2];

/// `dotProd`: the three products summed in the extended registers and stored as a
/// float (then reloaded).
pub fn dot_prod(a: V3, b: V3) -> f32 {
    ((a[0] as f64) * (b[0] as f64) + (a[1] as f64) * (b[1] as f64) + (a[2] as f64) * (b[2] as f64)) as f32
}

/// `vector_magnitude`: z*z + (y*y + x*x) summed in the extended registers and stored as
/// a float, then its square root stored as a float.
pub fn vector_magnitude(v: V3) -> f32 {
    let sum = ((v[2] as f64) * (v[2] as f64) + ((v[1] as f64) * (v[1] as f64) + (v[0] as f64) * (v[0] as f64))) as f32;
    (sum as f64).sqrt() as f32
}

/// `normalize`: below a magnitude of 1e-9 it answers (1, 0, 0)
/// otherwise 1/magnitude stored as a float times each component, each stored.
pub fn normalize(v: V3) -> V3 {
    let magnitude = vector_magnitude(v);
    if magnitude < 1e-9 {
        return [1.0, 0.0, 0.0];
    }
    let inverse = (1.0f64 / magnitude as f64) as f32;
    v.map(|c| inverse * c)
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// : where the line from `from` to `to` meets the plane (`normal`, `w`):
/// `from + t * (to - from)` with `t = -(w + dot(from, normal)) / dot(to - from, normal)`, or 0 when
/// the line runs along the plane. The differences, the dot products and the products with `t` are
/// each stored as floats.
pub fn plane_line_intersection(normal: V3, w: f32, from: V3, to: V3) -> V3 {
    let d = sub(to, from);
    let sum = |a: V3| ((a[2] as f64) * (normal[2] as f64) + ((a[1] as f64) * (normal[1] as f64) + (a[0] as f64) * (normal[0] as f64))) as f32;
    let denominator = sum(d);
    let t = if denominator != 0.0 { (-((w as f64) + sum(from) as f64) / denominator as f64) as f32 } else { 0.0 };
    [t * d[0] + from[0], t * d[1] + from[1], t * d[2] + from[2]]
}

/// : a point on the positive side of the plane (`dotProd(point, normal) + w > 0`)
/// moves to where the line from `light` to it meets the plane.
pub fn clip_point(point: &mut V3, light: V3, plane: [f32; 4]) {
    let normal = [plane[0], plane[1], plane[2]];
    if (dot_prod(*point, normal) as f64) + (plane[3] as f64) > 0.0 {
        *point = plane_line_intersection(normal, plane[3], light, *point);
    }
}

/// `ClipProjectionCaps`, for the cap points A (`a`) and B (`b`): if B is past the plane
/// and the plane's w is positive the volume is dropped (false); otherwise B, then A, are moved onto
/// the plane when past it (each against the line from the other:
/// for both, with A and B as they are when called).
pub fn clip_projection_caps(a: &mut V3, b: &mut V3, plane: [f32; 4]) -> bool {
    let normal = [plane[0], plane[1], plane[2]];
    if (dot_prod(*b, normal) as f64) + (plane[3] as f64) > 0.0 {
        if plane[3] > 0.0 {
            return false;
        }
        *b = plane_line_intersection(normal, plane[3], *a, *b);
    }
    if (dot_prod(*a, normal) as f64) + (plane[3] as f64) > 0.0 {
        *a = plane_line_intersection(normal, plane[3], *a, *b);
    }
    true
}

/// What `PartTriMesh::Project` builds for one part: the vertex buffer (for each vertex
/// on a silhouette edge its own position and the extruded one, then A and B), the silhouette edges
/// as pairs of mesh vertex indices and the index strip writes.
#[derive(Clone, Debug, PartialEq)]
pub struct Projection {
    pub vertices: Vec<V3>,
    pub edges: Vec<[u16; 2]>,
    /// `edges.len * 6` indices, drawn as one `GL_TRIANGLE_STRIP`.
    pub strip: Vec<u16>,
}

impl Projection {
    /// The strip as triangles, with the winding a GL triangle strip gives them (every second one
    /// flipped) and the degenerate ones (a repeated index: the joins between edges) left out.
    pub fn triangles(&self) -> Vec<[V3; 3]> {
        let s = &self.strip;
        let mut out = Vec::new();
        for i in 0..s.len().saturating_sub(2) {
            let (a, b, c) = if i % 2 == 0 { (s[i], s[i + 1], s[i + 2]) } else { (s[i + 1], s[i], s[i + 2]) };
            if a == b || b == c || a == c {
                continue;
            }
            if let (Some(&a), Some(&b), Some(&c)) = (self.vertices.get(a as usize), self.vertices.get(b as usize), self.vertices.get(c as usize)) {
                out.push([a, b, c]);
            }
        }
        out
    }
}

pub fn project_trimesh(vertices: &[V3], faces: &[Face], casts: bool, beaming: bool, light: V3, reach: f32, plane: [f32; 4]) -> Option<Projection> {
    if !casts && !beaming {
        return None;
    }
    // The cap points: the direction from the light to the part's origin; A is NEAR_CAP_SCALE (0)
    // times it, B is the light plus reach times it.
    let direction = normalize([-light[0], -light[1], -light[2]]);
    let mut a = direction.map(|c| NEAR_CAP_SCALE * c);
    let mut b = [0, 1, 2].map(|i| light[i] + reach * direction[i]);
    if !beaming && !clip_projection_caps(&mut a, &mut b, plane) {
        return None;
    }

    // : each face's distance from the light.
    let distance: Vec<f32> = projection_step_03(light, faces).iter().map(|f| f.distance).collect();

    // The silhouette: edge k of a face facing the light (distance >= 0) is on it when there is no
    // neighbour across it (-1) or the neighbour's distance has the other sign or is 0 (the product,
    // taken in extended precision, <= 0).
    let mut marked = vec![false; vertices.len()];
    let mut edges: Vec<[u16; 2]> = Vec::new();
    for (i, face) in faces.iter().enumerate() {
        if 0.0 > distance[i] {
            continue;
        }
        // A face naming a vertex the mesh doesn't have (a corrupt MDL) is left out: the engine would read stray memory.
        if face.vertices.iter().any(|&v| v as usize >= vertices.len()) {
            continue;
        }
        for k in 0..3 {
            let across = face.adjacent[k];
            let silhouette = across == u16::MAX || distance.get(across as usize).is_none_or(|&other| (distance[i] as f64) * (other as f64) <= 0.0);
            if silhouette {
                let (v0, v1) = (face.vertices[k], face.vertices[(k + 1) % 3]);
                if let Some(m) = marked.get_mut(v0 as usize) {
                    *m = true;
                }
                if let Some(m) = marked.get_mut(v1 as usize) {
                    *m = true;
                }
                edges.push([v0, v1]);
            }
        }
    }
    if edges.is_empty() {
        return None;
    }

    // : the marked vertices numbered from 1 in vertex order, each with its position
    // and the position pushed away from the light, both clipped to the plane
    // a far point behind its vertex collapsed onto it.
    let mut number: Vec<u16> = marked.iter().map(|&m| u16::from(m)).collect();
    let mut statics = VolumeStatics::default();
    let built = projection_step_02(&mut statics, &mut number, vertices, light, reach, plane, a, b, true, true);

    // : six indices an edge, A and B being the slots after the vertices.
    let strip = strip_indices(built.count, &edges, &number);
    Some(Projection { vertices: built.buffer, edges, strip })
}

/// One face as leaves it (0x10 bytes): its distance from the light, then the 12 bytes of the face's
/// (its neighbours and its vertices).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceDistance {
    pub distance: f32,
    pub adjacent: [u16; 3],
    pub vertices: [u16; 3],
}

pub fn projection_step_03(light: V3, faces: &[Face]) -> Vec<FaceDistance> {
    faces.iter().map(|f| FaceDistance { distance: (dot_prod(f.normal, light) as f64 + f.distance as f64) as f32, adjacent: f.adjacent, vertices: f.vertices }).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VolumeStatics {
    pub guard: u32,
    pub near: V3,
    pub far: V3,
    pub direction: V3,
}

/// What builds: the count it returns, the size it asks for and the
/// buffer: each numbered vertex's near and far points at its number's slot, then A and B.
#[derive(Clone, Debug, PartialEq)]
pub struct VolumeVertices {
    pub count: i32,
    pub size: u32,
    pub buffer: Vec<V3>,
}

/// An operation of the x87 at the game's 53 bits, stored as a float.
fn x87(v: f64) -> f32 {
    v as f32
}

#[allow(clippy::too_many_arguments)]
pub fn projection_step_02(s: &mut VolumeStatics, numbers: &mut [u16], vertices: &[V3], light: V3, reach: f32, plane: [f32; 4], a: V3, b: V3, clip: bool, collapse: bool) -> VolumeVertices {
    if s.guard & 1 == 0 {
        s.guard |= 1;
        s.direction = [0.0; 3];
    }
    if s.guard & 2 == 0 {
        s.guard |= 2;
        s.near = [0.0; 3];
        s.far = [0.0; 3];
    }
    let n = vertices.len().min(numbers.len());
    let mut count: i32 = 0;
    for v in numbers.iter_mut().take(n) {
        if *v == 1 {
            count += 1;
            *v = count as u16;
        }
    }
    let size = ((count * 2 + 2) * 0xc) as u32;
    let mut buffer = vec![[0.0f32; 3]; (count * 2 + 2).max(0) as usize];
    let w = f64::from;
    for (i, &position) in vertices.iter().enumerate().take(n) {
        let number = numbers[i];
        if number == 0 {
            continue;
        }
        let slot = (i32::from(number) - 1) * 2;
        s.near = position;
        let difference = [0, 1, 2].map(|k| x87(w(s.near[k]) - w(light[k])));
        s.direction = normalize(difference);
        let product = s.direction.map(|d| x87(w(reach) * w(d)));
        s.far = [0, 1, 2].map(|k| x87(w(light[k]) + w(product[k])));
        if clip {
            clip_point(&mut s.near, light, plane);
            clip_point(&mut s.far, light, plane);
        }
        if collapse {
            let d = [0, 1, 2].map(|k| x87(w(s.near[k]) - w(s.far[k])));
            let behind = x87((w(s.direction[0]) * w(d[0]) + w(s.direction[1]) * w(d[1])) + w(s.direction[2]) * w(d[2]));
            if behind > 0.0 {
                s.far = s.near;
            }
        }
        if let Some(pair) = buffer.get_mut(slot as usize..slot as usize + 2) {
            pair[0] = s.near;
            pair[1] = s.far;
        }
    }
    let at = (count * 2) as usize;
    buffer[at] = a;
    buffer[at + 1] = b;
    VolumeVertices { count, size, buffer }
}

/// index strip for `count` numbered vertices and the silhouette edges over their numbers
/// : six an edge, the even edges A, near0, near1, far0, far1, B and the odd ones the reverse (each
/// index a word: `2 * number - 2` and one more).
pub fn strip_indices(count: i32, edges: &[[u16; 2]], numbers: &[u16]) -> Vec<u16> {
    let slot_a = (count * 2) as u16;
    let slot_b = slot_a.wrapping_add(1);
    let mut strip = Vec::with_capacity(edges.len() * 6);
    for (e, edge) in edges.iter().enumerate() {
        let number = |v: u16| numbers.get(v as usize).copied().unwrap_or(0);
        let near0 = number(edge[0]).wrapping_mul(2).wrapping_sub(2);
        let near1 = number(edge[1]).wrapping_mul(2).wrapping_sub(2);
        let (far0, far1) = (near0.wrapping_add(1), near1.wrapping_add(1));
        if e % 2 == 0 {
            strip.extend([slot_a, near0, near1, far0, far1, slot_b]);
        } else {
            strip.extend([slot_b, far1, far0, near1, near0, slot_a]);
        }
    }
    strip
}

/// the game's functions and imports calls.
pub mod draw {
    pub const REQUEST_POOL: u32 = 0x0043_2eb0;
    pub const LOCK_POOL: u32 = 0x0043_2ee0;
    pub const UNLOCK_POOL: u32 = 0x0043_2f10;
    pub const SET_VERTEX_BUFFER: u32 = 0x0043_5180;
    /// The renderer dispatch table : the indices' offset; logged as this call
    /// with the renderer first.
    pub const INDEX_OFFSET: u32 = 0xf000_0014;
    /// : GL_EXT_stencil_two_side is there.
    pub const TWO_SIDE: u32 = 0x0048_4c20;
    /// glIsEnabled, glFrontFace, glStencilOp, glStencilFunc, glDrawElements and glActiveStencilFaceEXT.
    pub const IS_ENABLED: u32 = 0x0098_6378;
    pub const FRONT_FACE: u32 = 0x0098_637c;
    pub const STENCIL_OP: u32 = 0x0098_6364;
    pub const STENCIL_FUNC: u32 = 0x0098_6368;
    pub const DRAW_ELEMENTS: u32 = 0x0098_6320;
    pub const ACTIVE_STENCIL_FACE: u32 = 0x00a3_2b9c;
    pub const VERTEX_POOL: u32 = 0x00a1_dea4;
    pub const INDEX_POOL: u32 = 0x00a1_dea0;
    /// The front faces and the stencil operations.
    pub const FRONT_FACES: [u32; 2] = [0x900, 0x901];
    pub const STENCIL_OPS: [u32; 5] = [0x1e00, 0, 0x1e01, 0x1e02, 0x1e03];
    /// GLRender's capability table's GL_CULL_FACE.
    pub const CULL_FACE: u32 = 2884;
}

/// What calls besides the GL imports: the pools' memory and the renderer.
pub trait StripHost: crate::soft_shadows::SoftHost {
    /// RequestPool(kind, size, flags, 0, global): the pool it writes into the global.
    fn request_pool(&mut self, kind: u32, size: u32, flags: u32, global: u32) -> u32;
    /// A word into the locked index memory.
    fn write_u16(&mut self, at: u32, v: u16);
    /// _memcpy(to, from, bytes).
    fn copy(&mut self, to: u32, from: u32, bytes: u32);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StripGlobals {
    pub vertex_pool: u32,
    pub index_pool: u32,
    pub vertices: u32,
    pub renderer: u32,
    pub two_sided: u32,
    pub counter: u32,
}

pub fn projection_step_01(h: &mut impl StripHost, g: &mut StripGlobals, count: i32, edges: &[[u16; 2]], numbers: &[u16]) {
    use crate::soft_shadows::gl;
    use draw::*;
    if g.vertex_pool == 0 {
        g.vertex_pool = h.request_pool(0, 0x6000, 0x42, VERTEX_POOL);
    }
    if g.index_pool == 0 {
        g.index_pool = h.request_pool(1, 0x6000, 2, INDEX_POOL);
    }
    let n = edges.len() as u32;
    if n == 0 {
        return;
    }
    let indices = h.call(LOCK_POOL, &[g.index_pool, 0, n.wrapping_mul(12), 1]);
    for (k, &v) in strip_indices(count, edges, numbers).iter().enumerate() {
        h.write_u16(indices.wrapping_add(2 * k as u32), v);
    }
    h.call(UNLOCK_POOL, &[g.index_pool]);
    let bytes = ((count * 2 + 2) as u32).wrapping_mul(12);
    let memory = h.call(LOCK_POOL, &[g.vertex_pool, 0, bytes, 1]);
    h.copy(memory, g.vertices, bytes);
    h.call(UNLOCK_POOL, &[g.vertex_pool]);
    h.call(SET_VERTEX_BUFFER, &[0xc, 0, g.vertex_pool, 0]);
    let offset = h.call(INDEX_OFFSET, &[g.renderer, g.index_pool]);
    let draw = |h: &mut dyn crate::soft_shadows::SoftHost| {
        h.call(DRAW_ELEMENTS, &[5, n.wrapping_mul(6), 0x1403, offset]);
    };
    if g.two_sided != 0 && h.call(TWO_SIDE, &[]) != 0 {
        h.call(gl::DISABLE, &[0xb44]);
        h.call(gl::ENABLE, &[0x8910]);
        h.call(ACTIVE_STENCIL_FACE, &[0x405]);
        h.call(STENCIL_OP, &[0x1e00, 0x1e00, 0x8508]);
        h.call(gl::STENCIL_MASK, &[u32::MAX]);
        h.call(STENCIL_FUNC, &[0x207, 0, u32::MAX]);
        h.call(ACTIVE_STENCIL_FACE, &[0x404]);
        h.call(STENCIL_OP, &[0x1e00, 0x1e00, 0x8507]);
        h.call(gl::STENCIL_MASK, &[u32::MAX]);
        draw(h);
        h.call(gl::ENABLE, &[0xb44]);
        h.call(FRONT_FACE, &[FRONT_FACES[1]]);
        h.call(gl::DISABLE, &[0x8910]);
    } else {
        let was = h.call(IS_ENABLED, &[CULL_FACE]) & 0xff;
        h.call(gl::ENABLE, &[CULL_FACE]);
        h.call(FRONT_FACE, &[FRONT_FACES[0]]);
        h.call(STENCIL_OP, &[STENCIL_OPS[0], STENCIL_OPS[3], STENCIL_OPS[0]]);
        draw(h);
        h.call(FRONT_FACE, &[FRONT_FACES[1]]);
        h.call(STENCIL_OP, &[STENCIL_OPS[0], STENCIL_OPS[4], STENCIL_OPS[0]]);
        draw(h);
        if was == 0 {
            h.call(gl::DISABLE, &[CULL_FACE]);
        }
    }
    g.counter = g.counter.wrapping_add(n.wrapping_mul(8));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(normal: V3, distance: f32, adjacent: [u16; 3], vertices: [u16; 3]) -> Face {
        Face { normal, distance, material: 0, adjacent, vertices }
    }

    /// The faces of a tetrahedron with the MDL's adjacency (the face across edge k joins
    /// vertices k and k+1), wound counter-clockwise seen from outside. Vertices: 0 (0,0,0),
    /// 1 (1,0,0), 2 (0,1,0), 3 (0,0,1).
    fn tetrahedron() -> (Vec<V3>, Vec<Face>) {
        let vertices = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let s = 1.0 / 3f32.sqrt();
        let faces = vec![
            // base z = 0, seen from below: 0, 2, 1
            face([0.0, 0.0, -1.0], 0.0, [1, 3, 2], [0, 2, 1]),
            // x = 0 plane: 0, 3, 2 (normal -x)
            face([-1.0, 0.0, 0.0], 0.0, [2, 3, 0], [0, 3, 2]),
            // y = 0 plane: 0, 1, 3 (normal -y)
            face([0.0, -1.0, 0.0], 0.0, [0, 3, 1], [0, 1, 3]),
            // the slanted face: 1, 2, 3
            face([s, s, s], -s, [0, 1, 2], [1, 2, 3]),
        ];
        (vertices, faces)
    }

    #[test]
    fn the_helpers_round_where_game_stores() {
        // dotProd stores the sum as a float: 1 + 2^-30 (exact in the extended registers) is 1.
        let near_one = 1.0 + (-30f64).exp2() as f32;
        assert_eq!(near_one, 1.0);
        assert_eq!(dot_prod([1.0, 1e-9, 0.0], [1.0, 1.0, 0.0]), 1.0);
        assert_eq!(dot_prod([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]), 32.0);
        // normalize: 1/|v| stored, then each component times it stored; a zero vector is (1, 0, 0).
        assert_eq!(normalize([0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        assert_eq!(normalize([1e-10, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        assert_eq!(normalize([0.0, 3.0, 4.0]), [0.0, 0.6, 0.8]);
        let m = vector_magnitude([1.0, 2.0, 2.0]);
        assert_eq!(m, 3.0);
        // Above 1e-9 the compare falls through to the division.
        assert_eq!(normalize([0.0, 2e-9, 0.0]), [0.0, 1.0, 0.0]);
    }

    #[test]
    fn a_line_meets_a_plane_where_puts_it() {
        // The plane z = 2 (normal (0,0,1), w = -2); the line from (0,0,0) to (2,4,4) meets it at t = 0.5.
        let p = plane_line_intersection([0.0, 0.0, 1.0], -2.0, [0.0, 0.0, 0.0], [2.0, 4.0, 4.0]);
        assert_eq!(p, [1.0, 2.0, 2.0]);
        // Along the plane: t = 0, the first point.
        let q = plane_line_intersection([0.0, 0.0, 1.0], -2.0, [1.0, 1.0, 2.0], [3.0, 3.0, 2.0]);
        assert_eq!(q, [1.0, 1.0, 2.0]);
    }

    #[test]
    fn clip_projection_caps_follows_expected() {
        // The far plane the camera builds (a plane z = -far in view space, pulled in by 0.05):
        // normal (0, 0, -1), w = -far + 0.05. Points past it (z < -(far - 0.05)) are clipped.
        let plane = [0.0, 0.0, -1.0, -10.0 + 0.05];
        // Both inside: unchanged, kept.
        let (mut a, mut b) = ([0.0, 0.0, 0.0], [0.0, 0.0, -3.0]);
        assert!(clip_projection_caps(&mut a, &mut b, plane));
        assert_eq!((a, b), ([0.0, 0.0, 0.0], [0.0, 0.0, -3.0]));
        // B past the plane with w <= 0: B moves onto it, along the line from A.
        let (mut a, mut b) = ([0.0, 0.0, 0.0], [0.0, 0.0, -20.0]);
        assert!(clip_projection_caps(&mut a, &mut b, plane));
        assert_eq!(a, [0.0, 0.0, 0.0]);
        assert!((b[2] + 9.95).abs() < 1e-5, "{b:?}");
        // A past it as well (both beyond): A is clipped against the line from itself to the new B.
        let (mut a, mut b) = ([0.0, 0.0, -12.0], [0.0, 0.0, -20.0]);
        assert!(clip_projection_caps(&mut a, &mut b, plane));
        // B -> the intersection along A -> B (t = (-9.95 - -12)/(-8) ... the plane's side), then A.
        assert!(b[2] > -20.0);
        // w > 0 and B past the plane: the part is dropped.
        let (mut a, mut b) = ([0.0, 0.0, 0.0], [0.0, 0.0, 5.0]);
        assert!(!clip_projection_caps(&mut a, &mut b, [0.0, 0.0, 1.0, 1.0]));
        assert_eq!((a, b), ([0.0, 0.0, 0.0], [0.0, 0.0, 5.0]));
        // moves one point against the line from the light.
        let mut p = [0.0, 0.0, -20.0];
        clip_point(&mut p, [0.0, 0.0, 0.0], plane);
        assert!((p[2] + 9.95).abs() < 1e-5);
        let mut inside = [1.0, 2.0, -3.0];
        clip_point(&mut inside, [0.0, 0.0, 0.0], plane);
        assert_eq!(inside, [1.0, 2.0, -3.0]);
    }

    #[test]
    fn a_light_above_a_tetrahedron_gives_the_base_edges_as_the_silhouette() {
        let (vertices, faces) = tetrahedron();
        // A light above the apex's side, facing the slanted face and the two vertical ones? Put it
        // straight above the base's middle at (0.25, 0.25, 3): it faces the slanted face only (the
        // other three have normals pointing -x, -y, -z with the light at +x, +y, +z of them).
        let light = [0.25, 0.25, 3.0];
        let plane = [0.0, 0.0, -1.0, -5000.0];
        let p = project_trimesh(&vertices, &faces, true, false, light, 6.5, plane).expect("a volume");
        // The slanted face alone faces the light (distance >= 0): all three of its edges are silhouette.
        assert_eq!(p.edges, vec![[1, 2], [2, 3], [3, 1]]);
        // Vertices 1, 2, 3 are on it: slots (near, far) 0..6, then A, B.
        assert_eq!(p.vertices.len(), 3 * 2 + 2);
        assert_eq!(p.vertices[0], vertices[1]);
        assert_eq!(p.vertices[2], vertices[2]);
        assert_eq!(p.vertices[4], vertices[3]);
        // A is the part's origin, B the light plus reach times
        // the direction to the origin.
        assert_eq!(p.vertices[6].map(f32::abs), [0.0, 0.0, 0.0]);
        let toward = normalize([-0.25, -0.25, -3.0]);
        let b = [0, 1, 2].map(|i| light[i] + 6.5 * toward[i]);
        assert_eq!(p.vertices[7], b);
        // The strip: 6 an edge; even edges A, near0, near1, far0, far1, B; odd ones reversed.
        assert_eq!(p.strip, vec![6, 0, 2, 1, 3, 7, /* edge 1 */ 7, 5, 3, 4, 2, 6, /* edge 2 */ 6, 4, 0, 5, 1, 7]);
        // Each edge makes four real triangles; the joins make the strip's other triangles degenerate.
        assert_eq!(p.triangles().len(), 3 * 4);
        // A pushed vertex lies on its ray from the light, reach (6.5) from it.
        for v in 0..3 {
            let near = p.vertices[v * 2];
            let far = p.vertices[v * 2 + 1];
            let ray = normalize(sub(near, light));
            let want = [0, 1, 2].map(|i| light[i] + 6.5 * ray[i]);
            assert_eq!(far, want);
        }
    }

    /// Faces for triangles (counter-clockwise seen from outside) with the plane of each and the
    /// neighbour across every edge, the way the MDL compiler writes them.
    fn faces_of(vertices: &[V3], triangles: &[[u16; 3]]) -> Vec<Face> {
        let mut faces: Vec<Face> = triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| vertices[i as usize]);
                let (u, v) = (sub(b, a), sub(c, a));
                let n = normalize([u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]);
                face(n, -dot_prod(n, a), [u16::MAX; 3], *t)
            })
            .collect();
        for i in 0..faces.len() {
            for k in 0..3 {
                let (p, q) = (faces[i].vertices[k], faces[i].vertices[(k + 1) % 3]);
                if let Some(j) = (0..faces.len()).find(|&j| (0..3).any(|m| faces[j].vertices[m] == q && faces[j].vertices[(m + 1) % 3] == p)) {
                    faces[i].adjacent[k] = j as u16;
                }
            }
        }
        faces
    }

    /// A cube of side 2 about the origin, split into 12 triangles.
    fn cube() -> (Vec<V3>, Vec<Face>) {
        let vertices: Vec<V3> = (0..8).map(|i| [if i & 1 == 0 { -1.0 } else { 1.0 }, if i & 2 == 0 { -1.0 } else { 1.0 }, if i & 4 == 0 { -1.0 } else { 1.0 }]).collect();
        let quads: [[u16; 4]; 6] = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        let triangles: Vec<[u16; 3]> = quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect();
        let faces = faces_of(&vertices, &triangles);
        (vertices, faces)
    }

    #[test]
    fn the_volume_is_closed_and_wound_one_way() {
        // A cube about the origin (A, the origin, is inside it) lit from above: the top face is the
        // lit side, its four outline edges are the silhouette, the near cap is a cone from the origin
        // up to them, the far cap a cone from B down from the far ring.
        let (vertices, faces) = cube();
        assert!(faces.iter().all(|f| f.adjacent.iter().all(|&a| a != u16::MAX)), "a closed mesh");
        let light = [0.3, 0.2, 3.0];
        let plane = [0.0, 0.0, -1.0, -5000.0];
        let p = project_trimesh(&vertices, &faces, true, false, light, 6.5, plane).unwrap();
        assert_eq!(p.edges.len(), 4);
        let mut edges: std::collections::HashMap<([u32; 3], [u32; 3]), i32> = std::collections::HashMap::new();
        let key = |v: V3| v.map(f32::to_bits);
        for t in p.triangles() {
            for k in 0..3 {
                let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
                *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
            }
        }
        // A closed, consistently wound surface: each undirected edge is used once each way.
        assert!(edges.values().all(|&n| n == 0), "{edges:?}");
        // And wound outward: the game's stencil counts a front face (counter-clockwise) down and a
        // back face up, so the volume's faces must turn their front to the outside.
        let inside = [0.0, 0.0, -1.0];
        for [a, b, c] in p.triangles() {
            let (u, v) = (sub(b, a), sub(c, a));
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            assert!(dot_prod(n, sub(a, inside)) > 0.0, "{a:?} {b:?} {c:?} faces in");
        }
    }

    #[test]
    fn a_face_across_an_edge_that_also_faces_the_light_has_no_side_there() {
        // A light off to the +x +y +z side of the tetrahedron faces the slanted face and, with it
        // placed at (3, 3, -3), nothing else but the base (z = 0, normal -z) is lit from above... use
        // (3, 3, -1): the base faces +... the base normal is -z and the light is below: lit.
        let (vertices, faces) = tetrahedron();
        let light = [3.0, 3.0, -1.0];
        let plane = [0.0, 0.0, -1.0, -5000.0];
        let p = project_trimesh(&vertices, &faces, true, false, light, 6.5, plane).expect("a volume");
        // The base and the slanted face are lit: they share the edge 1-2 (the base's edge 2, the
        // slanted face's edge 0) which is therefore no silhouette edge.
        assert!(!p.edges.iter().any(|e| *e == [2, 1] || *e == [1, 2]), "{:?}", p.edges);
        // The rest of their outline is: the base's 0-2 and 1-0 edges, the slanted face's 2-3 and 3-1.
        let mut e = p.edges.clone();
        e.sort();
        // (Each keeps the direction of its lit face's edge.)
        assert_eq!(e, vec![[0, 2], [1, 0], [2, 3], [3, 1]]);
    }

    #[test]
    fn the_neighbour_test_is_a_product_at_most_zero() {
        // A face exactly edge-on to the light (distance 0) next to a lit one: the product is 0,
        // so the shared edge is a silhouette edge, and the edge-on face itself (0 >= 0) is lit too.
        let vertices = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]];
        let faces = vec![
            face([0.0, 0.0, 1.0], 0.0, [1, u16::MAX, u16::MAX], [0, 1, 2]),
            face([1.0, 0.0, 0.0], -1.0, [0, u16::MAX, u16::MAX], [1, 3, 2]),
        ];
        // Light at (1, 0.5, 4): face 0's distance is 4 (lit); face 1's is 1 - 1 = 0 (edge-on).
        let p = project_trimesh(&vertices, &faces, true, false, [1.0, 0.5, 4.0], 6.5, [0.0, 0.0, -1.0, -5000.0]).unwrap();
        // Face 0: its edge 0 (to face 1, product 4 * 0 = 0) is on the silhouette, and so are the two open ones (-1).
        assert!(p.edges.contains(&[0, 1]));
        assert_eq!(p.edges.iter().filter(|e| **e == [0, 1] || **e == [1, 2] || **e == [2, 0]).count(), 3);
        // Face 1 (distance 0, not < 0) is processed too: its three edges all have a neighbour or -1.
        assert!(p.edges.len() > 3);
    }

    #[test]
    fn nothing_is_built_without_the_bytes_or_when_the_far_cap_is_clipped_away() {
        let (vertices, faces) = tetrahedron();
        let light = [0.25, 0.25, 3.0];
        let plane = [0.0, 0.0, -1.0, -5000.0];
        // Neither the shadow byte nor the beaming byte.
        assert!(project_trimesh(&vertices, &faces, false, false, light, 6.5, plane).is_none());
        // A plane with a positive w that B lies past: a non-beaming part is dropped, a beaming one is not.
        let behind = [0.0, 0.0, -1.0, 1.0];
        assert!(project_trimesh(&vertices, &faces, true, false, light, 6.5, behind).is_none());
        assert!(project_trimesh(&vertices, &faces, false, true, light, 6.5, behind).is_some());
    }

    #[test]
    fn a_far_vertex_collapses_onto_its_near_point() {
        // A vertex farther from the light than the reach: its pushed point (reach along the ray) is
        // nearer the light than the vertex, so the 0 < dir . (near - far) test collapses it.
        let (vertices, faces) = tetrahedron();
        let light = [0.25, 0.25, 3.0];
        let p = project_trimesh(&vertices, &faces, true, false, light, 1.0, [0.0, 0.0, -1.0, -5000.0]).unwrap();
        for v in 0..3 {
            assert_eq!(p.vertices[v * 2], p.vertices[v * 2 + 1], "vertex {v}");
        }
    }

    /// A host that logs calls and keeps its memory writes.
    #[derive(Default)]
    struct Log {
        calls: Vec<(u32, Vec<u32>)>,
        words: Vec<(u32, u16)>,
        copies: Vec<(u32, u32, u32)>,
    }

    impl crate::soft_shadows::SoftHost for Log {
        fn call(&mut self, f: u32, args: &[u32]) -> u32 {
            self.calls.push((f, args.to_vec()));
            match f {
                draw::LOCK_POOL => args[0] * 0x1000,
                draw::INDEX_OFFSET => 0x40,
                _ => 0,
            }
        }
        fn generate(&mut self, _: u32, _: u32) -> u32 {
            0
        }
        fn get_integer(&mut self, _: u32) -> u32 {
            0
        }
        fn text(&mut self, _: u32, _: &[u32], _: &str) {}
    }

    impl StripHost for Log {
        fn request_pool(&mut self, kind: u32, _: u32, _: u32, _: u32) -> u32 {
            kind + 1
        }
        fn write_u16(&mut self, at: u32, v: u16) {
            self.words.push((at, v));
        }
        fn copy(&mut self, to: u32, from: u32, bytes: u32) {
            self.copies.push((to, from, bytes));
        }
    }

    #[test]
    fn the_strip_draws_two_stencil_passes_without_two_sided_stencil() {
        // Two edges over vertices numbered 1 and 2 (count 2): A = 4, B = 5.
        let mut h = Log::default();
        let mut g = StripGlobals { vertices: 0x9000, renderer: 0x7000, ..Default::default() };
        projection_step_01(&mut h, &mut g, 2, &[[0, 1], [1, 0]], &[1, 2]);
        assert_eq!((g.vertex_pool, g.index_pool, g.counter), (1, 2, 16));
        let words: Vec<u16> = h.words.iter().map(|w| w.1).collect();
        assert_eq!(words, vec![4, 0, 2, 1, 3, 5, 5, 1, 3, 0, 2, 4]);
        assert_eq!(h.words[0].0, 0x2000);
        // (2 * 2 + 2) * 12 bytes of the vertices into the vertex pool's memory.
        assert_eq!(h.copies, vec![(0x1000, 0x9000, 72)]);
        let draws: Vec<&Vec<u32>> = h.calls.iter().filter(|c| c.0 == draw::DRAW_ELEMENTS).map(|c| &c.1).collect();
        assert_eq!(draws, vec![&vec![5, 12, 0x1403, 0x40]; 2]);
        let ops: Vec<&Vec<u32>> = h.calls.iter().filter(|c| c.0 == draw::STENCIL_OP).map(|c| &c.1).collect();
        assert_eq!(ops, vec![&vec![0x1e00, 0x1e02, 0x1e00], &vec![0x1e00, 0x1e03, 0x1e00]]);
        // GL_CULL_FACE was off (glIsEnabled answered 0): turned off again at the end.
        assert_eq!(h.calls.last().unwrap(), &(crate::soft_shadows::gl::DISABLE, vec![draw::CULL_FACE]));
    }

    #[test]
    fn skins_and_the_beam_colour_are_expected_constants() {
        const { assert!(!SKIN_PROJECT_ENABLED) };
        assert_eq!(NEAR_CAP_SCALE, 0.0);
        assert_eq!(BEAM_COLOUR, [1.0, 1.0, 1.0, 0.2]);
    }
}
