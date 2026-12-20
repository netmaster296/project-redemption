use crate::geometry::{r, w};
use crate::mesh_io::{AabbWords, CollisionMesh, Corners, ExoList, RoomSurfaceMesh};
use crate::surface_mesh::Decline;

/// : a fresh AABB node: the box zero, face -1, 4, split axis 0, children -1.
pub fn aabb_node() -> AabbWords {
    [0, 0, 0, 0, 0, 0, u32::MAX, 4, 0, u32::MAX, u32::MAX]
}

impl<T: Clone> ExoList<T> {
    /// Allocate(n): a block of `n` (the entries kept
    /// the new ones `fresh`); the count is not changed.
    pub fn reserve(&mut self, n: u32) {
        self.allocated = n;
        self.items.truncate(n as usize);
    }

    /// (SetSize): 0 frees the block; else Allocate(n) and the count is n (new entries
    /// `fresh`).
    pub fn set_size(&mut self, n: u32, fresh: T) {
        if n == 0 {
            if self.allocated != 0 || !self.items.is_empty() {
                self.allocated = 0;
            }
            self.items.clear();
        } else {
            self.reserve(n);
            self.items.resize(n as usize, fresh);
        }
    }

    /// : the count set to 0, then each of `other`'s entries added.
    pub fn assign(&mut self, other: &ExoList<T>) {
        self.items.clear();
        for item in &other.items {
            self.add(item.clone());
        }
    }

    /// : the block freed, the data pointer cleared (the count and allocation are left
    /// as they were in the engine; here the list is empty).
    pub fn free(&mut self) {
        self.items.clear();
    }
}

fn face_word(mesh: &CollisionMesh, flat: i64) -> Result<u32, Decline> {
    let faces = mesh.faces.as_ref().ok_or(Decline::NullArray)?;
    let i = usize::try_from(flat).map_err(|_| Decline::OutOfRange)?;
    faces.get(i / 3).ok_or(Decline::OutOfRange)?[i % 3].ok_or(Decline::UnwrittenArray)
}

/// : for a mesh with walkable faces, a new adjacency (walkable * 3 entries, all
/// -1), then each walkable face's sides matched against every later walkable face's sides in both
/// directions (its corners as `a b c a c b a`, the six pairs in turn). A flag that persists across
/// every loop takes the matches in twos: the first of a pair only sets it, the second records both
/// sides (side `k - 1` for the first three pairs, `6 - k` for the reversed ones) and clears it.
pub fn compute_adjacency(room: &mut RoomSurfaceMesh) -> Result<(), Decline> {
    let walkable = room.mesh.walkable;
    if walkable == 0 {
        return Ok(());
    }
    // operator new(walkable * 3 * 4) and (walkable * 7 * 4), each overflow asking 0xffffffff.
    let n = walkable as u64;
    if n * 12 > u32::MAX as u64 || n * 28 > u32::MAX as u64 || n * 28 > crate::mesh_io::MAX_ARRAY_BYTES {
        return Err(Decline::Allocation);
    }
    let count = walkable as i32;
    let mut adjacency = vec![-1i32; (count.max(0) as usize) * 3];
    let mut corners: Vec<[i32; 7]> = Vec::with_capacity(count.max(0) as usize);
    for c in 0..count {
        let flat = c as i64 * 3;
        let (a, b, d) = (face_word(&room.mesh, flat)? as i32, face_word(&room.mesh, flat + 1)? as i32, face_word(&room.mesh, flat + 2)? as i32);
        corners.push([a, b, d, a, d, b, a]);
    }
    let side = |k: usize| -> i32 { if k < 4 { (k % 4) as i32 - 1 } else { 6 - k as i32 } };
    let mut flag = false;
    for c in 0..count as usize {
        for k in 1..7 {
            for other in c + 1..count as usize {
                for l in 1..7 {
                    if corners[c][k - 1] == corners[other][l - 1] && corners[c][k] == corners[other][l] {
                        if flag {
                            let mine = c as i32 * 3 + side(k);
                            let theirs = other as i32 * 3 + side(l);
                            adjacency[mine as usize] = theirs;
                            adjacency[theirs as usize] = mine;
                            flag = false;
                        } else {
                            flag = true;
                        }
                    }
                }
            }
        }
    }
    room.adjacency = Some(adjacency);
    Ok(())
}

/// The next corner of a face's side: `edge + 1`, or back to the face's first for its third side.
fn next(edge: i32) -> i32 {
    if edge % 3 == 2 { edge - 2 } else { edge + 1 }
}

/// : for a mesh with walkable faces, every walkable side without a neighbour (adjacency
/// -1, in order) is a perimeter edge; the loops are walked from the first edge not yet taken, each
/// next edge the first untaken one that starts where the last one ends, until one ends where the
/// loop began; the edge count so far is added to the perimeters unless that list was set from
/// a file, and the edges, in walk order, to the edge list as {edge, -1} unless it was.
pub fn compute_perimeters(room: &mut RoomSurfaceMesh) -> Result<(), Decline> {
    let walkable = room.mesh.walkable as i32;
    if walkable == 0 {
        return Ok(());
    }
    let adjacency = room.adjacency.as_ref().ok_or(Decline::NullArray)?;
    let mut open: Vec<i32> = Vec::new();
    for k in 0..walkable.wrapping_mul(3).max(0) {
        if *adjacency.get(k as usize).ok_or(Decline::OutOfRange)? == -1 {
            open.push(k);
        }
    }
    let n = open.len();
    let mut taken = open.clone();
    let mut ordered: Vec<i32> = Vec::with_capacity(n);
    let mut done = 0usize;
    let vertex = |room: &RoomSurfaceMesh, flat: i32| face_word(&room.mesh, flat as i64);
    while done < n {
        let first = taken.iter().position(|&e| e != -1).ok_or(Decline::OutOfRange)?;
        ordered.push(open[first]);
        done += 1;
        taken[first] = -1;
        let mut edge = open[first];
        let start = vertex(room, edge)?;
        loop {
            let end = vertex(room, next(edge))?;
            let mut found = None;
            for k in 0..n {
                if taken[k] != -1 && end == vertex(room, open[k])? {
                    found = Some(k);
                    break;
                }
            }
            // No edge goes on from here: the engine searches again forever.
            let k = found.ok_or(Decline::OpenPerimeter)?;
            ordered.push(open[k]);
            edge = open[k];
            taken[k] = -1;
            done += 1;
            if start == vertex(room, next(edge))? {
                if room.perimeters_set == 0 {
                    room.perimeters.add(done as u32);
                }
                break;
            }
        }
    }
    for e in ordered {
        if room.edges_set == 0 {
            room.edges.add([e as u32, u32::MAX]);
        }
    }
    Ok(())
}

/// : perimeter edge `edge`'s start (the vertex of face side `edges[edge].0`), Ok(None)
/// (the output zeroed) when `edge` is not below the edge count.
pub fn edge_start(room: &RoomSurfaceMesh, edge: i32) -> Result<Option<[u32; 3]>, Decline> {
    if edge >= room.edges.items.len() as i32 {
        return Ok(None);
    }
    let index = edge_vertex_index(room, edge)?;
    let vertices = room.mesh.vertices.as_ref().ok_or(Decline::NullArray)?;
    vertices.get(index).copied().map(Some).ok_or(Decline::OutOfRange)
}

fn edge_vertex_index(room: &RoomSurfaceMesh, edge: i32) -> Result<usize, Decline> {
    let pair = usize::try_from(edge).ok().and_then(|e| room.edges.items.get(e)).ok_or(Decline::OutOfRange)?;
    let v = face_word(&room.mesh, pair[0] as i32 as i64)?;
    usize::try_from(v as i32).map_err(|_| Decline::OutOfRange)
}

/// : perimeter edge `edge`'s start vertex overwritten with `point`; false (nothing
/// written) when `edge` is not below the edge count.
pub fn set_edge_start(room: &mut RoomSurfaceMesh, edge: i32, point: [u32; 3]) -> Result<bool, Decline> {
    if edge >= room.edges.items.len() as i32 {
        return Ok(false);
    }
    let index = edge_vertex_index(room, edge)?;
    let vertices = room.mesh.vertices.as_mut().ok_or(Decline::NullArray)?;
    *vertices.get_mut(index).ok_or(Decline::OutOfRange)? = point;
    Ok(true)
}

/// : perimeter edge `edge`'s start and the next edge's start (edge 0's after the last)
/// None (both outputs zeroed) when `edge` is not below the edge count.
pub fn edge_ends(room: &RoomSurfaceMesh, edge: i32) -> Result<Option<Corners>, Decline> {
    let count = room.edges.items.len() as i32;
    if edge >= count {
        return Ok(None);
    }
    let start = edge_start(room, edge)?.ok_or(Decline::OutOfRange)?;
    let following = if edge + 1 == count { 0 } else { edge + 1 };
    let end = edge_start(room, following)?.ok_or(Decline::OutOfRange)?;
    Ok(Some((start, end)))
}

/// : the room beyond perimeter edge `edge` (its pair's second word).
pub fn edge_room(room: &RoomSurfaceMesh, edge: i32) -> Result<u32, Decline> {
    usize::try_from(edge).ok().and_then(|e| room.edges.items.get(e)).map(|p| p[1]).ok_or(Decline::OutOfRange)
}

fn fl(v: [u32; 3]) -> [f32; 3] {
    v.map(f32::from_bits)
}

/// The squared distance as keeps it: each difference and square a float, the sum of the
/// first two squares plus the third on the FPU (not stored).
fn distance_unstored(a: [f32; 3], b: [f32; 3]) -> f64 {
    let d = [r(w(a[0]) - w(b[0])), r(w(a[1]) - w(b[1])), r(w(a[2]) - w(b[2]))];
    let s = d.map(|c| r(w(c) * w(c)));
    w(s[0]) + w(s[1]) + w(s[2])
}

/// : the same sum stored as a float.
fn distance_stored(a: [f32; 3], b: [f32; 3]) -> f32 {
    r(distance_unstored(a, b))
}

/// on `room`: 0 for a mesh loaded binary; else for
/// each of its perimeter edges, each of `other`'s whose start lies closer than `threshold` (squared
/// `sum < threshold`) gets its start vertex moved onto this one's; the count of moves.
pub fn stitch_vertices(room: &RoomSurfaceMesh, other: &mut RoomSurfaceMesh, threshold: f32) -> Result<u32, Decline> {
    if room.mesh.binary != 0 {
        return Ok(0);
    }
    let mut moved = 0;
    let mut i = 0;
    while i < room.edges.items.len() as i32 {
        let mine = edge_start(room, i)?.unwrap_or([0; 3]);
        let mut j = 0;
        while j < other.edges.items.len() as i32 {
            let theirs = edge_start(other, j)?.unwrap_or([0; 3]);
            if distance_unstored(fl(mine), fl(theirs)) < w(threshold) {
                set_edge_start(other, j, mine)?;
                moved += 1;
            }
            j += 1;
        }
        i += 1;
    }
    Ok(moved)
}

/// The same pass when both meshes are one room.
pub fn stitch_vertices_self(room: &mut RoomSurfaceMesh, threshold: f32) -> Result<u32, Decline> {
    let copy = room.clone();
    if copy.mesh.binary != 0 {
        return Ok(0);
    }
    let mut moved = 0;
    let mut i = 0;
    while i < room.edges.items.len() as i32 {
        let mine = edge_start(room, i)?.unwrap_or([0; 3]);
        let mut j = 0;
        while j < room.edges.items.len() as i32 {
            let theirs = edge_start(room, j)?.unwrap_or([0; 3]);
            if distance_unstored(fl(mine), fl(theirs)) < w(threshold) {
                set_edge_start(room, j, mine)?;
                moved += 1;
            }
            j += 1;
        }
        i += 1;
    }
    Ok(moved)
}

/// One side's walk over its perimeter edges as takes them: each edge's start and end
/// the end of a loop's last edge being the loop's first start (the perimeters' ends say where loops
/// close).
fn loop_edges(room: &RoomSurfaceMesh) -> Result<Vec<Corners>, Decline> {
    let mut out = Vec::new();
    let mut first = [0u32; 3];
    let mut ended = 0usize;
    let count = room.edges.items.len() as i32;
    for i in 0..count {
        let (start, mut end) = edge_ends(room, i)?.unwrap_or(([0; 3], [0; 3]));
        if i == 0 {
            first = start;
        }
        let close = *room.perimeters.items.get(ended).ok_or(Decline::OutOfRange)?;
        if i == (close as i32).wrapping_sub(1) {
            ended += 1;
            std::mem::swap(&mut end, &mut first);
        }
        out.push((start, end));
    }
    Ok(out)
}

/// on `room`: 0 for a mesh loaded binary; else each of
/// its perimeter edges whose ends lie within 0.01 (squared, each sum a float) of the reversed ends of
/// one of `other`'s gets the room `b` beyond it, and that edge of `other` the room `a`; the count.
pub fn stitch_edges(room: &mut RoomSurfaceMesh, other: Option<&mut RoomSurfaceMesh>, a: u32, b: u32) -> Result<u32, Decline> {
    if room.mesh.binary != 0 {
        return Ok(0);
    }
    let mine = loop_edges(room)?;
    let theirs = match &other {
        Some(o) => loop_edges(o)?,
        None => mine.clone(),
    };
    let mut matched = Vec::new();
    for (i, &(p, q)) in mine.iter().enumerate() {
        for (j, &(s, t)) in theirs.iter().enumerate() {
            if w(distance_stored(fl(p), fl(t))) < 0.01 && w(distance_stored(fl(q), fl(s))) < 0.01 {
                matched.push((i, j));
            }
        }
    }
    let count = matched.len() as u32;
    match other {
        Some(o) => {
            for (i, j) in matched {
                room.edges.items[i][1] = b;
                o.edges.items[j][1] = a;
            }
        }
        None => {
            for (i, j) in matched {
                room.edges.items[i][1] = b;
                room.edges.items[j][1] = a;
            }
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh_io::{RoomSurfaceMesh, TYPE_MDL};
    use crate::test_mesh;

    fn text_room(faces: &[[u32; 3]], vertices: &[[f32; 3]]) -> RoomSurfaceMesh {
        let mut room = RoomSurfaceMesh::new(&test_mesh::materials());
        assert_eq!(room.mesh.text_type, TYPE_MDL);
        room.mesh.vertices = Some(vertices.iter().map(|v| v.map(f32::to_bits)).collect());
        room.mesh.vertex_count = vertices.len() as u32;
        room.mesh.faces = Some(faces.iter().map(|f| f.map(Some)).collect());
        room.mesh.face_count = faces.len() as u32;
        room.mesh.walkable = faces.len() as u32;
        room
    }

    #[test]
    fn a_node_is_built_empty() {
        assert_eq!(aabb_node(), [0, 0, 0, 0, 0, 0, u32::MAX, 4, 0, u32::MAX, u32::MAX]);
    }

    #[test]
    fn two_triangles_share_a_side_and_have_one_loop() {
        // A square: (0,1,2) and (0,2,3) share 0-2 (the first's side 2, the second's side 0).
        let mut room = text_room(&[[0, 1, 2], [0, 2, 3]], &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]]);
        compute_adjacency(&mut room).unwrap();
        assert_eq!(room.adjacency.as_deref(), Some(&[-1, -1, 3, 2, -1, -1][..]));
        compute_perimeters(&mut room).unwrap();
        let edges: Vec<u32> = room.edges.items.iter().map(|e| e[0]).collect();
        assert_eq!(edges, [0, 1, 4, 5]);
        assert_eq!((room.perimeters.items.clone(), room.edges.allocated), (vec![4], 16));
        assert_eq!(edge_ends(&room, 3).unwrap().map(|(a, b)| (fl(a), fl(b))), Some(([0.0, 1.0, 0.0], [0.0, 0.0, 0.0])));
        assert_eq!(edge_start(&room, 4).unwrap(), None);
    }

    #[test]
    fn the_flag_drops_every_other_match() {
        // A fan of three triangles around vertex 0: the middle one meets both, and the flag pairs a
        // match from one neighbour with one from the other.
        let mut room = text_room(&[[0, 1, 2], [0, 2, 3], [0, 3, 4]], &[[0.0; 3]; 5]);
        compute_adjacency(&mut room).unwrap();
        assert_eq!(room.adjacency.as_deref(), Some(&[-1, -1, 3, 2, -1, 6, 5, -1, -1][..]));
    }

    #[test]
    fn an_open_perimeter_is_declined() {
        let mut room = text_room(&[[0, 1, 2]], &[[0.0; 3]; 3]);
        room.adjacency = Some(vec![-1, 7, 7]);
        assert_eq!(compute_perimeters(&mut room), Err(Decline::OpenPerimeter));
    }

    #[test]
    fn close_edges_are_stitched_both_ways() {
        let v = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let mut left = text_room(&[[0, 1, 2], [0, 2, 3]], &v);
        let w2 = [[1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [1.0, 1.0, 0.0]];
        let mut right = text_room(&[[0, 1, 2], [0, 2, 3]], &w2);
        for room in [&mut left, &mut right] {
            compute_adjacency(room).unwrap();
            compute_perimeters(room).unwrap();
        }
        assert_eq!(stitch_edges(&mut left, Some(&mut right), 0, 1).unwrap(), 1);
        assert_eq!(left.edges.items[1], [1, 1]);
        assert_eq!(edge_room(&right, 3).unwrap(), 0);
        // The shared corners are within reach of each other: each of left's four starts moves the
        // right's starts it is near.
        assert_eq!(stitch_vertices(&left, &mut right, 0.01).unwrap(), 2);
    }
}
