//! Where the engine runs it: (a mesh built from the ASCII model parser, when its
//! material has a bump map that is not a linear procedural texture: the vertex row grows by 0x24
//! bytes, flag 0x80, and the basis is written of each row) and PartSkin::PostProcess
//! . A mesh read from a binary.mdl/.mdx carries the basis
//! in its MDX rows already (tsl-formats' `tangent_spaces`), written by the toolset.

use crate::aur_math::{self, V3};

#[inline]
fn w(x: f32) -> f64 {
    f64::from(x)
}

#[inline]
fn r(x: f64) -> f32 {
    x as f32
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TangentVertex {
    pub position: V3,
    pub uv: [f32; 2],
}

/// One face: its three vertex indices
/// its normal (the normal-table entry the face's record names) and its smoothing group (a bit
/// set: faces share a vertex's basis only where their groups have a bit in common).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TangentFace {
    pub corners: [i16; 3],
    pub normal: V3,
    pub smoothing: u32,
}

/// The basis the engine stores for a vertex: tangent, bitangent, normal.
pub type Basis = [f32; 9];

/// Vector::Normalize and `normalize`: the length (the squares' sum stored as
/// a float, the root as a float); under 1e-9 the vector (1, 0, 0), else each part times the
/// reciprocal of the length (stored as a float), the product stored. (A length of exactly 1e-9
/// or NaN, takes the division: the engine jumps on the compare's parity.)
pub fn normalize(v: V3) -> V3 {
    let length = aur_math::magnitude(v);
    if w(length) < 1e-9 {
        return [1.0, 0.0, 0.0];
    }
    let inverse = r(1.0 / w(length));
    [r(w(v[0]) * w(inverse)), r(w(v[1]) * w(inverse)), r(w(v[2]) * w(inverse))]
}

pub fn transpose3(m: [f32; 9]) -> [f32; 9] {
    [m[0], m[3], m[6], m[1], m[4], m[7], m[2], m[5], m[8]]
}

/// A face's own basis: the first loop of CalculateTangentSpaceBasis. `e1 = p1 - p0`, `e2 = p2 - p0`
/// `du1 = u1 - u0`, `dv1 = v1 - v0`, `du2`, `dv2` likewise (each a stored float); then, each
/// product stored and each difference stored
///
/// - first = normalize(du1 * e2 - du2 * e1)
/// - second = normalize(dv1 * e2 - dv2 * e1)
/// - third = first x second (each part the difference of two products in doubles, stored)
///
/// and where the normal points away from the face's own (dot < 0, the dot's sum stored as a
/// float) the bitangent and the normal are negated. (the engine has a byte flag that would also
/// negate the tangent and the bitangent; it is cleared at the start and nothing sets it.)
pub fn face_basis(p: [TangentVertex; 3], face_normal: V3) -> Basis {
    let e1 = aur_math::sub(p[1].position, p[0].position);
    let e2 = aur_math::sub(p[2].position, p[0].position);
    let du1 = r(w(p[1].uv[0]) - w(p[0].uv[0]));
    let dv1 = r(w(p[1].uv[1]) - w(p[0].uv[1]));
    let du2 = r(w(p[2].uv[0]) - w(p[0].uv[0]));
    let dv2 = r(w(p[2].uv[1]) - w(p[0].uv[1]));
    let mul = |s: f32, v: V3| [r(w(s) * w(v[0])), r(w(s) * w(v[1])), r(w(s) * w(v[2]))];
    let diff = |a: V3, b: V3| [r(w(a[0]) - w(b[0])), r(w(a[1]) - w(b[1])), r(w(a[2]) - w(b[2]))];
    let tangent = normalize(diff(mul(du1, e2), mul(du2, e1)));
    let mut bitangent = normalize(diff(mul(dv1, e2), mul(dv2, e1)));
    let mut normal = aur_math::cross(tangent, bitangent);
    // L38c = f32(n.z * f.z + (n.y * f.y + n.x * f.x)).
    let dot = r(w(normal[2]) * w(face_normal[2]) + (w(normal[1]) * w(face_normal[1]) + w(normal[0]) * w(face_normal[0])));
    if dot < 0.0 {
        bitangent = bitangent.map(|c| r(-w(c)));
        normal = normal.map(|c| r(-w(c)));
    }
    [tangent[0], tangent[1], tangent[2], bitangent[0], bitangent[1], bitangent[2], normal[0], normal[1], normal[2]]
}

/// Why a mesh cannot be run: a face names a vertex that is not there (the engine would read through
/// whatever pointer is in the vertex table).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadCorner {
    pub face: usize,
    pub corner: usize,
    pub index: i16,
}

/// CalculateTangentSpaceBasis whole: the basis of every vertex a face names, as the engine leaves it
/// in the vertex rows.
///
/// For each face, in order, and each corner, in order: the faces to add up are the face itself
/// then, for each other face in order, once for every one of its corners whose position equals this
/// corner's position exactly (a float compare, a NaN never equal) while the two faces' smoothing
/// groups share a bit. The three triples are added up in that order (each sum stored as a float
/// from zero), each normalized, and written to the corner's vertex, so a vertex a later face names
/// ends with the last face's sum (the sums agree between faces that share the position and group
/// but a face's own bit and its place first in the list can change the order of the additions).
pub fn tangent_space_basis(vertices: &[TangentVertex], faces: &[TangentFace]) -> Result<Vec<Option<Basis>>, BadCorner> {
    let vertex = |face: usize, corner: usize| -> Result<TangentVertex, BadCorner> {
        let index = faces[face].corners[corner];
        usize::try_from(index).ok().and_then(|i| vertices.get(i)).copied().ok_or(BadCorner { face, corner, index })
    };
    let mut records: Vec<Basis> = Vec::with_capacity(faces.len());
    for (f, face) in faces.iter().enumerate() {
        records.push(face_basis([vertex(f, 0)?, vertex(f, 1)?, vertex(f, 2)?], face.normal));
    }
    let mut out: Vec<Option<Basis>> = vec![None; vertices.len()];
    for (f, face) in faces.iter().enumerate() {
        for cc in 0..3 {
            let here = vertex(f, cc)?.position;
            let mut list = vec![f];
            for (g, other) in faces.iter().enumerate() {
                if g == f {
                    continue;
                }
                for k in 0..3 {
                    let there = vertex(g, k)?.position;
                    let same = here[0] == there[0] && here[1] == there[1] && here[2] == there[2];
                    if same && other.smoothing & face.smoothing != 0 {
                        list.push(g);
                    }
                }
            }
            let mut sum = [0.0f32; 9];
            for &g in &list {
                for (s, c) in sum.iter_mut().zip(records[g]) {
                    *s = r(w(*s) + w(c));
                }
            }
            let tangent = normalize([sum[0], sum[1], sum[2]]);
            let bitangent = normalize([sum[3], sum[4], sum[5]]);
            let normal = normalize([sum[6], sum[7], sum[8]]);
            let all = [tangent[0], tangent[1], tangent[2], bitangent[0], bitangent[1], bitangent[2], normal[0], normal[1], normal[2]];
            // turns the matrix and the stores below turn it back: the stored nine are
            // the nine as normalized.
            let stored = transpose3(transpose3(all));
            out[face.corners[cc] as usize] = Some(stored);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(position: V3, u: f32, vv: f32) -> TangentVertex {
        TangentVertex { position, uv: [u, vv] }
    }

    /// The unit quad's triangle with uv = (x, y): the game's first vector `du1 * e2 - du2 * e1` is
    /// 1 * (0, 1, 0) - 0 = +y (it runs along the edge the u steps do not follow), the second
    /// `dv1 * e2 - dv2 * e1` = 0 - 1 * (1, 0, 0) = -x, and their cross product +z (every part exact).
    #[test]
    fn an_axis_aligned_triangle_has_the_axes() {
        let b = face_basis([v([0.0, 0.0, 0.0], 0.0, 0.0), v([1.0, 0.0, 0.0], 1.0, 0.0), v([0.0, 1.0, 0.0], 0.0, 1.0)], [0.0, 0.0, 1.0]);
        assert_eq!(b, [0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
    }

    /// A face whose own normal points the other way gets its bitangent and normal negated (the
    /// tangent stays).
    #[test]
    fn a_flipped_face_negates_the_bitangent_and_the_normal() {
        let b = face_basis([v([0.0, 0.0, 0.0], 0.0, 0.0), v([1.0, 0.0, 0.0], 1.0, 0.0), v([0.0, 1.0, 0.0], 0.0, 1.0)], [0.0, 0.0, -1.0]);
        assert_eq!(b, [0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, -1.0]);
    }

    /// A degenerate face (all uv equal): both vectors are shorter than 1e-9 and become (1, 0, 0),
    /// their cross product is 0 and the normal is not negated (0 < 0 is false).
    #[test]
    fn a_degenerate_face_takes_the_unit_x() {
        let b = face_basis([v([0.0; 3], 0.5, 0.5), v([1.0, 0.0, 0.0], 0.5, 0.5), v([0.0, 1.0, 0.0], 0.5, 0.5)], [0.0, 0.0, 1.0]);
        assert_eq!(b, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    }

    /// normalize: the length is a float, the reciprocal a float: (3, 4, 0) has length 5, the
    /// reciprocal 0.2 (as a float 0.2), 3 * 0.2f = 0.6000000238418579 stored as the float 0.6.
    #[test]
    fn normalize_matches_expected() {
        assert_eq!(normalize([3.0, 4.0, 0.0]), [0.6f32, 0.8f32, 0.0]);
        assert_eq!(normalize([0.0; 3]), [1.0, 0.0, 0.0]);
        assert_eq!(normalize([1e-10, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        assert_eq!(transpose3([0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]), [0.0, 3.0, 6.0, 1.0, 4.0, 7.0, 2.0, 5.0, 8.0]);
    }

    /// Two coplanar triangles sharing an edge (a quad): the corners at the shared positions are
    /// averaged over both faces, and all four vertices come out the same.
    #[test]
    fn a_quad_shares_its_corners() {
        let vertices = [v([0.0, 0.0, 0.0], 0.0, 0.0), v([1.0, 0.0, 0.0], 1.0, 0.0), v([1.0, 1.0, 0.0], 1.0, 1.0), v([0.0, 1.0, 0.0], 0.0, 1.0)];
        let faces = [
            TangentFace { corners: [0, 1, 2], normal: [0.0, 0.0, 1.0], smoothing: 1 },
            TangentFace { corners: [0, 2, 3], normal: [0.0, 0.0, 1.0], smoothing: 1 },
        ];
        let out = tangent_space_basis(&vertices, &faces).unwrap();
        for basis in out {
            assert_eq!(basis.unwrap(), [0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        }
    }

    /// Faces with no smoothing bit in common do not average, and a vertex no face names is not
    /// written; a corner naming a missing vertex is refused.
    #[test]
    fn smoothing_groups_and_missing_vertices() {
        // A fold: face 0 in the z = 0 plane, face 1 in the x = 0 plane sharing the edge (0,0,0)-(0,1,0).
        let vertices = [
            v([0.0, 0.0, 0.0], 0.0, 0.0),
            v([1.0, 0.0, 0.0], 1.0, 0.0),
            v([0.0, 1.0, 0.0], 0.0, 1.0),
            v([0.0, 0.0, 1.0], 1.0, 0.0),
            v([0.0, 1.0, 1.0], 1.0, 1.0),
            v([9.0, 9.0, 9.0], 0.0, 0.0),
        ];
        let faces = [
            TangentFace { corners: [0, 1, 2], normal: [0.0, 0.0, 1.0], smoothing: 1 },
            TangentFace { corners: [0, 3, 4], normal: [1.0, 0.0, 0.0], smoothing: 2 },
        ];
        let out = tangent_space_basis(&vertices, &faces).unwrap();
        assert!(out[5].is_none());
        // Vertex 0 is named by both faces; the last one to write it (face 1) wins, and with the
        // groups apart its basis is face 1's alone: its normal is +x.
        let b = out[0].unwrap();
        assert!((b[6] - 1.0).abs() < 1e-6 && b[7].abs() < 1e-6 && b[8].abs() < 1e-6, "{b:?}");
        // Joined by a shared bit, vertex 0 averages the two faces' normals: (1, 0, 1) / sqrt 2.
        let mut joined = faces;
        joined[0].smoothing = 3;
        let b = tangent_space_basis(&vertices, &joined).unwrap()[0].unwrap();
        assert!((b[6] - 0.70710677).abs() < 1e-6 && (b[8] - 0.70710677).abs() < 1e-6, "{b:?}");
        let bad = [TangentFace { corners: [0, 1, 9], normal: [0.0, 0.0, 1.0], smoothing: 1 }];
        assert_eq!(tangent_space_basis(&vertices, &bad), Err(BadCorner { face: 0, corner: 2, index: 9 }));
    }
}
