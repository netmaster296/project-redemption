use crate::mesh::Placement;
use tsl_formats::bwm::Vec3;
use tsl_formats::lyt::{scan_float, scan_int};

/// CSWDoorSurfaceMesh's and CSWPlaceableSurfaceMesh's vtables.
pub const DOOR_VTABLE: u32 = 0x0099_b4c4;
pub const PLACEABLE_VTABLE: u32 = 0x0099_b54c;
/// The resource types CSWCollisionMesh's constructor gets: the text model and the binary
/// walkmesh.
pub const TYPE_MDL: u16 = 0x7d2;
pub const TYPE_DWK: u16 = 0x804;
pub const TYPE_PWK: u16 = 0x805;

/// The line buffer LoadMeshText allocates (operator new(0x100)) and LoadMeshString's limit.
const LINE: usize = 0x100;
/// The largest array the standalone flow lets the setters allocate (bytes): the heap gives the engine more, but a
/// walkmesh never needs it.
const MAX_ARRAY_BYTES: u64 = 1 << 24;

/// Why the standalone flow doesn't take a text: the engine would read what nothing wrote or write outside the mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decline {
    /// The line buffer's bytes past everything written so far.
    UnwrittenBuffer,
    /// A local the engine reads before any line set it (the name says which).
    Uninitialized(&'static str),
    /// The door's use index is still -1 (or anything but 0 and 1) at a dummy node's position.
    UseIndex(u32),
    /// An array the setters would allocate past MAX_ARRAY_BYTES.
    Allocation,
    /// A faces block on a mesh loaded binary (the setter keeps the file's arrays).
    BinaryArrays,
    /// An array the engine would read or write through a null pointer (mesh_io, text_mesh, outline).
    NullArray,
    /// An index outside its array, a table past the file's end, or a tree that loops.
    OutOfRange,
    /// An array word nothing wrote (the heap's garbage) that the engine would use or write out.
    UnwrittenArray,
    /// A perimeter walk that finds no next edge: the engine loops forever.
    OpenPerimeter,
}

/// The CSWCollisionMesh fields the text loaders read and write.
#[derive(Clone, Debug, PartialEq)]
pub struct TextMesh {
    pub placement: Placement,
    /// +4, the walkmesh type: nonzero, leaves a point as it is.
    pub world_space: bool,
    /// : loaded from a binary walkmesh (SetVertexCount then keeps the arrays).
    pub binary: bool,
    pub vertex_count: u32,
    pub vertices: Option<Vec<[u32; 3]>>,
    pub face_count: u32,
    pub faces: Option<Vec<[Option<u32>; 3]>>,
    pub materials: Option<Vec<Option<u32>>>,
    pub normals: Option<usize>,
    pub distances: Option<usize>,
    pub use_positions: [[u32; 3]; 2],
}

impl TextMesh {
    /// As CSWCollisionMesh's constructor leaves it: placed at the origin, w = 1, no arrays.
    pub fn new() -> TextMesh {
        TextMesh {
            placement: Placement { position: [0.0; 3], offset: [0.0; 3], orientation: [1.0, 0.0, 0.0, 0.0] },
            world_space: false,
            binary: false,
            vertex_count: 0,
            vertices: None,
            face_count: 0,
            faces: None,
            materials: None,
            normals: None,
            distances: None,
            use_positions: [[0; 3]; 2],
        }
    }

    /// : a point into the mesh's coordinates (as it is for a mesh whose +4 is set).
    fn to_local(&self, point: [u32; 3]) -> [u32; 3] {
        if self.world_space { point } else { bits(self.placement.to_local(floats(point))) }
    }

    fn set_vertex_array(&mut self, n: u32) -> Result<(), Decline> {
        self.vertex_count = n;
        if n as u64 * 12 > MAX_ARRAY_BYTES {
            return Err(Decline::Allocation);
        }
        self.vertices = Some(vec![[0; 3]; n as usize]);
        Ok(())
    }

    /// CSWCollisionMesh::SetVertexCount: = n and, for a mesh not
    /// loaded binary, the face (n * 3 wrapping, times 4), material and distance arrays left as the
    /// heap gives them and a zeroed normal array.
    fn set_face_arrays(&mut self, n: u32) -> Result<(), Decline> {
        self.face_count = n;
        if self.binary {
            return Ok(());
        }
        let sized = |bytes: u64| -> Result<Option<usize>, Decline> {
            if bytes > MAX_ARRAY_BYTES { Err(Decline::Allocation) } else { Ok(Some(bytes as usize)) }
        };
        let faces = sized(n.wrapping_mul(3) as u64 * 4)?;
        let materials = sized(n as u64 * 4)?;
        let normals = sized(n as u64 * 12)?;
        self.faces = faces.map(|b| vec![[None; 3]; b / 12]);
        self.materials = materials.map(|b| vec![None; b / 4]);
        self.distances = materials.map(|b| b / 4);
        self.normals = normals.map(|b| b / 12);
        Ok(())
    }
}

impl Default for TextMesh {
    fn default() -> TextMesh {
        TextMesh::new()
    }
}

/// What a text load did besides the mesh: LoadMeshText's answer, and whether it freed its line
/// buffer (the placeable's vertex block that runs out of lines returns without freeing it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextLoad {
    pub answer: u32,
    pub freed_buffer: bool,
}

/// The 0x100-byte line buffer and the data cursor (LoadMeshString's two in-out arguments).
pub(crate) struct Lines<'a> {
    data: &'a [u8],
    at: usize,
    buffer: [Option<u8>; LINE],
}

impl<'a> Lines<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Lines<'a> {
        Lines { data, at: 0, buffer: [None; LINE] }
    }

    pub(crate) fn remaining(&self) -> usize {
        self.data.len() - self.at
    }

    /// CSWCollisionMesh::LoadMeshString with the buffer and its size 0x100: 0 with no
    /// data left; else up to the newline or 255 characters, the last one taken overwritten by NUL.
    pub(crate) fn next(&mut self) -> bool {
        if self.remaining() == 0 {
            return false;
        }
        let mut k: usize = 0;
        loop {
            let c = self.data[self.at];
            self.buffer[k] = Some(c);
            self.at += 1;
            if k >= LINE - 1 || c == b'\n' || self.remaining() == 0 {
                break;
            }
            k += 1;
        }
        self.buffer[k] = Some(0);
        true
    }

    pub(crate) fn byte(&self, at: usize) -> Result<u8, Decline> {
        self.buffer.get(at).copied().flatten().ok_or(Decline::UnwrittenBuffer)
    }

    /// strncmp(buffer + at, text, n) == 0, reading as the CRT does (to the first difference or NUL).
    pub(crate) fn starts(&self, at: usize, text: &[u8], n: usize) -> Result<bool, Decline> {
        for i in 0..n {
            let a = self.byte(at + i)?;
            let b = text.get(i).copied().unwrap_or(0);
            if a != b {
                return Ok(false);
            }
            if a == 0 {
                return Ok(true);
            }
        }
        Ok(true)
    }

    /// _strnicmp(buffer + at, text, n) == 0 (ASCII letters folded, the "C" locale).
    fn starts_nocase(&self, at: usize, text: &[u8], n: usize) -> Result<bool, Decline> {
        for i in 0..n {
            let a = self.byte(at + i)?.to_ascii_lowercase();
            let b = text.get(i).copied().unwrap_or(0).to_ascii_lowercase();
            if a != b {
                return Ok(false);
            }
            if a == 0 {
                return Ok(true);
            }
        }
        Ok(true)
    }

    /// The string sscanf reads from `at`: up to its NUL.
    pub(crate) fn text(&self, at: usize) -> Result<Vec<u8>, Decline> {
        let mut out = Vec::new();
        let mut i = at;
        loop {
            let b = self.byte(i)?;
            if b == 0 {
                return Ok(out);
            }
            out.push(b);
            i += 1;
        }
    }
}

/// `sscanf(text, "%f %f ...")` into locals that keep the values it doesn't reach.
pub(crate) fn scan_floats(text: &[u8], out: &mut [u32]) {
    let mut at = 0;
    for slot in out {
        match scan_float(text, at) {
            Some((v, next)) => {
                *slot = v.to_bits();
                at = next;
            }
            None => break,
        }
    }
}

/// `sscanf(text, "%d %d ...")` into locals that keep what it doesn't reach (None: never set).
pub(crate) fn scan_ints(text: &[u8], out: &mut [&mut Option<u32>]) {
    let mut at = 0;
    for slot in out.iter_mut() {
        match scan_int(text, at) {
            Some((v, next)) => {
                **slot = Some(v as u32);
                at = next;
            }
            None => break,
        }
    }
}

/// The locals both loaders keep across lines.
struct Held {
    /// The last position line (zeros to start).
    position: [u32; 3],
    /// The last vertex line (zeros to start).
    vertex: [u32; 3],
    vertex_count: Option<u32>,
    face_count: Option<u32>,
    face: [Option<u32>; 3],
    /// The door's material local (the placeable scans straight into the array).
    material: Option<u32>,
}

impl Held {
    fn new() -> Held {
        Held { position: [0; 3], vertex: [0; 3], vertex_count: None, face_count: None, face: [None; 3], material: None }
    }
}

fn bits(v: Vec3) -> [u32; 3] {
    v.map(f32::to_bits)
}

fn floats(v: [u32; 3]) -> Vec3 {
    v.map(f32::from_bits)
}

/// The vertex block: `verts N` (or `vertices N`) then N lines of three floats. Ok(false): the data
/// ran out inside it.
fn vertex_block(mesh: &mut TextMesh, lines: &mut Lines, held: &mut Held, at: usize) -> Result<bool, Decline> {
    let mut p = at;
    if lines.starts(p, b"verts", 5)? {
        p += 5;
    }
    if lines.starts(p, b"vertices", 8)? {
        p += 8;
    }
    let text = lines.text(p)?;
    let mut count = held.vertex_count;
    scan_ints(&text, &mut [&mut count]);
    held.vertex_count = count;
    let n = count.ok_or(Decline::Uninitialized("the vertex count"))?;
    mesh.set_vertex_array(n)?;
    let mut i: i32 = 0;
    while i < n as i32 {
        if !lines.next() {
            return Ok(false);
        }
        let text = lines.text(0)?;
        scan_floats(&text, &mut held.vertex);
        let vertices = mesh.vertices.as_mut().ok_or(Decline::Allocation)?;
        *vertices.get_mut(i as usize).ok_or(Decline::Allocation)? = held.vertex;
        i += 1;
    }
    Ok(true)
}

/// The face block: `faces N` then N lines of eight integers (three vertex indices, the smoothing
/// group, three texture indices, the material). The door scans the material into a local
/// (`direct` false), the placeable straight into the mesh's array. Ok(false): the data ran out.
fn face_block(mesh: &mut TextMesh, lines: &mut Lines, held: &mut Held, at: usize, direct: bool) -> Result<bool, Decline> {
    let p = at + 5;
    let text = lines.text(p)?;
    let mut count = held.face_count;
    scan_ints(&text, &mut [&mut count]);
    held.face_count = count;
    let n = count.ok_or(Decline::Uninitialized("the face count"))?;
    if mesh.binary && n as i32 > 0 {
        return Err(Decline::BinaryArrays);
    }
    mesh.set_face_arrays(n)?;
    let mut i: i32 = 0;
    while i < n as i32 {
        if !lines.next() {
            return Ok(false);
        }
        let text = lines.text(0)?;
        let [a, b, c] = &mut held.face;
        let (mut d, mut e, mut f, mut g) = (None, None, None, None);
        let index = i as usize;
        let materials = mesh.materials.as_mut().ok_or(Decline::Allocation)?;
        let slot = materials.get_mut(index).ok_or(Decline::Allocation)?;
        if direct {
            scan_ints(&text, &mut [a, b, c, &mut d, &mut e, &mut f, &mut g, slot]);
        } else {
            scan_ints(&text, &mut [a, b, c, &mut d, &mut e, &mut f, &mut g, &mut held.material]);
            *slot = Some(held.material.ok_or(Decline::Uninitialized("the face's material"))?);
        }
        let face = held.face.map(|v| v.ok_or(Decline::Uninitialized("a face's vertex index")));
        let faces = mesh.faces.as_mut().ok_or(Decline::Allocation)?;
        *faces.get_mut(index).ok_or(Decline::Allocation)? = [Some(face[0]?), Some(face[1]?), Some(face[2]?)];
        i += 1;
    }
    Ok(true)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoorType {
    pub door_type: u32,
    /// The name up to its NUL ("closed", "open1", "open2" or " ").
    pub name: Vec<u8>,
}

/// SetDoorType: the type and its name (strcpy'd into : the bytes after the NUL keep
/// what was there).
pub fn set_door_type(door_type: u32) -> DoorType {
    let name: &[u8] = match door_type {
        0 => b"closed",
        1 => b"open1",
        2 => b"open2",
        _ => b" ",
    };
    DoorType { door_type, name: name.to_vec() }
}

/// SetDoorType's write into the 8 bytes (strcpy: the name and its NUL).
pub fn write_door_name(field: &mut [u8; 8], door: &DoorType) {
    for (k, &b) in door.name.iter().chain(&[0]).enumerate() {
        field[k] = b;
    }
}

/// CSWDoorSurfaceMesh::LoadMeshText: a door's walkmesh from an ASCII model. Nodes
/// `node trimesh??_DWK_wg_<state>` (the door's own state name, compared on 5 characters, or the
/// node is passed over) give the offset (`position`), the vertices and the faces; nodes
/// `node dummy??_DWK_dp_<state>_01` / `_02` the two use positions (`position`, into the mesh's
/// coordinates). Answers 1 whenever its buffer could be allocated.
pub fn door_load_mesh_text(mesh: &mut TextMesh, door: &DoorType, data: &[u8]) -> Result<TextLoad, Decline> {
    let mut lines = Lines::new(data);
    let mut held = Held::new();
    let mut state: u32 = u32::MAX;
    let mut use_index: u32 = u32::MAX;
    let (mut in_node, mut found, mut trimesh) = (false, false, false);
    let mut name = door.name.clone();
    name.push(0);
    let name_matches = |lines: &Lines, p: usize| -> Result<bool, Decline> { lines.starts(p, &name, 5) };
    while lines.remaining() > 0 && lines.next() {
        let mut p = 0;
        while matches!(lines.byte(p)?, b' ' | b'\t') {
            p += 1;
        }
        if lines.starts(p, b"node", 4)? {
            p += 4;
            in_node = false;
            if lines.starts(p, b" trimesh ", 9)? {
                p += 11;
                if lines.starts_nocase(p, b"_DWK_wg_", 8)? {
                    p += 8;
                    state = if name_matches(&lines, p)? { door.door_type } else { u32::MAX };
                    in_node = true;
                    found = true;
                    trimesh = true;
                    continue;
                }
            }
            if lines.starts(p, b" dummy ", 7)? {
                p += 9;
                if lines.starts_nocase(p, b"_DWK_dp_", 8)? {
                    p += 8;
                    trimesh = false;
                    in_node = true;
                    found = true;
                    if name_matches(&lines, p)? {
                        state = door.door_type;
                        p += door.name.len();
                    }
                    if lines.starts(p, b"_01", 3)? {
                        use_index = 0;
                    } else if lines.starts(p, b"_02", 3)? {
                        use_index = 1;
                    }
                    continue;
                }
            }
        }
        if lines.starts(p, b"endnode", 7)? {
            in_node = false;
            state = u32::MAX;
            continue;
        }
        if !in_node || state == u32::MAX {
            continue;
        }
        if lines.starts(p, b"position", 8)? {
            let text = lines.text(p + 8)?;
            scan_floats(&text, &mut held.position);
            if trimesh {
                mesh.placement.offset = floats(held.position);
            } else {
                let k = use_index & 0xff;
                if k > 1 {
                    return Err(Decline::UseIndex(use_index));
                }
                mesh.use_positions[k as usize] = mesh.to_local(held.position);
            }
            continue;
        }
        if !trimesh {
            continue;
        }
        if lines.starts(p, b"orientation", 11)? {
            // sscanf("%f %f %f %f") into locals nothing reads (a quaternion made and dropped).
            continue;
        }
        if lines.starts(p, b"verts", 5)? || lines.starts(p, b"vertices", 8)? {
            if !vertex_block(mesh, &mut lines, &mut held, p)? {
                return Ok(TextLoad { answer: 1, freed_buffer: true });
            }
            continue;
        }
        if lines.starts(p, b"faces", 5)? && !face_block(mesh, &mut lines, &mut held, p, false)? {
            return Ok(TextLoad { answer: 1, freed_buffer: true });
        }
    }
    // Without a walkmesh node the dispatch table's first entry is called: nothing.
    let _ = found;
    Ok(TextLoad { answer: 1, freed_buffer: true })
}

/// CSWPlaceableSurfaceMesh::LoadMeshText: a placeable's walkmesh from an ASCII model.
/// Any `node trimesh` node gives the offset, the vertices and the faces (the material scanned
/// straight into the mesh's array); `node dummy????pwk_use01` (or `pwk_dp_use_`, `02`) marks the
/// next position line as a use position. A position line outside a trimesh node with no use point
/// pending answers 0, as does running out of lines in a vertex block (without freeing the buffer)
/// or a face block.
pub fn placeable_load_mesh_text(mesh: &mut TextMesh, data: &[u8]) -> Result<TextLoad, Decline> {
    let mut lines = Lines::new(data);
    let mut held = Held::new();
    let (mut in_node, mut found) = (false, false);
    let mut use_point: u8 = 0;
    while lines.remaining() > 0 && lines.next() {
        let mut p = 0;
        while matches!(lines.byte(p)?, b' ' | b'\t') {
            p += 1;
        }
        if lines.starts(p, b"node", 4)? {
            p += 4;
            in_node = false;
            if lines.starts(p, b" trimesh ", 9)? {
                in_node = true;
                found = true;
            } else if lines.starts(p, b" dummy ", 7)? {
                p += 11;
                let mut named = false;
                if lines.starts_nocase(p, b"pwk_use", 7)? {
                    p += 7;
                    named = true;
                } else if lines.starts_nocase(p, b"pwk_dp_use_", 11)? {
                    p += 11;
                    named = true;
                }
                if named {
                    if lines.starts(p, b"01", 2)? {
                        use_point = 1;
                    } else if lines.starts(p, b"02", 2)? {
                        use_point = 2;
                    }
                }
            }
            continue;
        }
        if lines.starts(p, b"position", 8)? {
            let text = lines.text(p + 8)?;
            scan_floats(&text, &mut held.position);
            if use_point == 0 && in_node {
                mesh.placement.offset = floats(held.position);
            } else if (1..=2).contains(&use_point) {
                mesh.use_positions[use_point as usize - 1] = mesh.to_local(held.position);
                use_point = 0;
            } else {
                return Ok(TextLoad { answer: 0, freed_buffer: true });
            }
            continue;
        }
        if !in_node {
            continue;
        }
        if lines.starts(p, b"endnode", 7)? {
            in_node = false;
            use_point = 0;
            continue;
        }
        if lines.starts(p, b"orientation", 11)? {
            continue;
        }
        if lines.starts(p, b"verts", 5)? || lines.starts(p, b"vertices", 8)? {
            if !vertex_block(mesh, &mut lines, &mut held, p)? {
                return Ok(TextLoad { answer: 0, freed_buffer: false });
            }
            continue;
        }
        if lines.starts(p, b"faces", 5)? && !face_block(mesh, &mut lines, &mut held, p, true)? {
            return Ok(TextLoad { answer: 0, freed_buffer: true });
        }
    }
    let _ = found;
    Ok(TextLoad { answer: 1, freed_buffer: true })
}

/// CSWDoorSurfaceMesh::GetResourceForBinaryWalkMesh: the resref of the door's binary
/// walkmesh, the model's resref followed by the door
/// type as `%d`, cut to 16 characters and lowercased (CResRef's operator= from a CExoString).
pub fn binary_walkmesh_resref(resref: &[u8; 16], door_type: u32) -> [u8; 16] {
    let len = resref.iter().position(|&b| b == 0).unwrap_or(16);
    let text = [&resref[..len], (door_type as i32).to_string().as_bytes()].concat();
    let mut out = [0u8; 16];
    for (o, b) in out.iter_mut().zip(text.iter()) {
        *o = b.to_ascii_lowercase();
    }
    out
}

pub fn door_use_positions(relative: [[u32; 3]; 2], absolute: Option<[[u32; 3]; 2]>) -> Option<[[u32; 3]; 2]> {
    let absolute = absolute?;
    let mut out = relative;
    for k in 0..2 {
        let v = floats(absolute[k]);
        let zero = v[0] == 0.0 && v[1] == 0.0 && v[2] == 0.0;
        if !zero {
            out[k] = absolute[k];
        }
    }
    Some(out)
}

/// The door walkmesh as the game holds it once loaded from its binary file: tsl-formats' parse with
/// [`door_use_positions`] applied (`use_positions` from the header's absolute ones where set).
pub fn door_walkmesh(mut mesh: tsl_formats::bwm::Walkmesh) -> tsl_formats::bwm::Walkmesh {
    let relative = mesh.use_positions.map(bits);
    let absolute = mesh.world_use_positions.map(bits);
    if let Some(positions) = door_use_positions(relative, Some(absolute)) {
        mesh.use_positions = positions.map(floats);
    }
    mesh
}

pub fn door_saved_use_positions(world_space: bool, placement: &Placement, use_positions: [[u32; 3]; 2]) -> [[u32; 3]; 2] {
    if world_space {
        return use_positions;
    }
    use_positions.map(|u| bits(placement.to_world(floats(u))))
}

/// CResBWM::IsBinary: strncmp(data, "BWM V1.0", 8) == 0. None where the compare would
/// run past `data`.
pub fn is_binary(data: &[u8]) -> Option<bool> {
    for (i, &want) in b"BWM V1.0".iter().enumerate() {
        let b = *data.get(i)?;
        if b != want {
            return Some(false);
        }
    }
    Some(true)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResBwm {
    pub res_data: u32,
    pub res_size: u32,
    pub serviced: u32,
    pub size: u32,
    pub data: u32,
    pub header: u32,
}

impl ResBwm {
    pub fn new(res_data: u32, res_size: u32) -> ResBwm {
        ResBwm { res_data, res_size, ..ResBwm::default() }
    }

    pub fn on_resource_serviced(&mut self, bytes: &[u8]) -> Option<u32> {
        if self.res_data == 0 {
            return Some(0);
        }
        if self.serviced != 0 {
            return Some(1);
        }
        self.size = self.res_size;
        self.data = self.res_data;
        self.header = self.data;
        if !is_binary(bytes)? {
            self.header = 0;
        }
        self.serviced = 1;
        Some(1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResMdl {
    pub flag_20: u32,
    pub words: [u32; 3],
}

impl ResMdl {
    pub fn new() -> ResMdl {
        ResMdl { flag_20: 1, words: [0; 3] }
    }
}

impl Default for ResMdl {
    fn default() -> ResMdl {
        ResMdl::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn door(t: u32) -> DoorType {
        set_door_type(t)
    }

    #[test]
    fn set_door_type_names_the_three_states() {
        assert_eq!(set_door_type(0).name, b"closed");
        assert_eq!(set_door_type(1).name, b"open1");
        assert_eq!(set_door_type(2).name, b"open2");
        assert_eq!(set_door_type(7).name, b" ");
        assert_eq!(set_door_type(u32::MAX).name, b" ");
        let mut field = *b"XXXXXXXX";
        write_door_name(&mut field, &set_door_type(1));
        assert_eq!(&field, b"open1\0XX");
    }

    #[test]
    fn the_binary_walkmesh_is_the_model_and_the_state() {
        let mut model = [0u8; 16];
        model[..9].copy_from_slice(b"DOR_LHR01");
        assert_eq!(&binary_walkmesh_resref(&model, 2)[..10], b"dor_lhr012");
        // 16 characters without a NUL: the state is cut off.
        let full = *b"ABCDEFGHIJKLMNOP";
        assert_eq!(&binary_walkmesh_resref(&full, 1), b"abcdefghijklmnop");
        assert_eq!(&binary_walkmesh_resref(&model, u32::MAX)[..11], b"dor_lhr01-1");
    }

    /// The door's binary loader takes the header's absolute use positions where they aren't zero
    /// : dor_dan011's second use
    /// position is (0, 0, 0) relative and (-2.5654, 0, 0) absolute.
    #[test]
    fn a_doors_absolute_use_positions_replace_the_relative_ones() {
        let rel = [[0.0f32, 0.805_916, 0.0], [0.0, 0.0, 0.0]].map(bits);
        let abs = [[-0.05f32, 0.665_916, 0.0], [0.0, -0.0, 0.0]].map(bits);
        assert_eq!(door_use_positions(rel, Some(abs)), Some([abs[0], rel[1]]));
        let nan = [[f32::NAN, 0.0, 0.0], [0.0; 3]].map(bits);
        assert_eq!(door_use_positions(rel, Some(nan)).unwrap()[0], nan[0]);
        assert_eq!(door_use_positions(rel, None), None);
    }

    fn text(lines: &[&str]) -> Vec<u8> {
        lines.iter().map(|l| format!("{l}\n")).collect::<String>().into_bytes()
    }

    #[test]
    fn a_door_text_gives_its_walkmesh_and_use_points() {
        let data = text(&[
            "node trimesh dr_DWK_wg_closed",
            "  position 1 2 3",
            "  orientation 0 0 1 0.5",
            "  verts 3",
            "    0 0 0",
            "    1 0 0",
            "    0 1",
            "  faces 2",
            "    0 1 2 1 0 0 0 4",
            "    2 1",
            "endnode",
            "node dummy dr_DWK_dp_closed_01",
            "  position 5 6 7",
            "endnode",
        ]);
        let mut mesh = TextMesh::new();
        let out = door_load_mesh_text(&mut mesh, &door(0), &data).unwrap();
        assert_eq!(out, TextLoad { answer: 1, freed_buffer: true });
        assert_eq!(mesh.placement.offset, [1.0, 2.0, 3.0]);
        let v = |x: f32, y: f32, z: f32| [x, y, z].map(f32::to_bits);
        // A short vertex line keeps the last value scanned for what it lacks.
        assert_eq!(mesh.vertices.as_deref(), Some(&[v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0), v(0.0, 1.0, 0.0)][..]));
        let faces = mesh.faces.clone().unwrap();
        assert_eq!(faces[1], [Some(2), Some(1), Some(2)]);
        assert_eq!(mesh.materials.clone().unwrap(), [Some(4), Some(4)]);
        // The use point in the mesh's coordinates: less the offset.
        assert_eq!(mesh.use_positions[0], v(4.0, 4.0, 4.0));
    }

    #[test]
    fn another_states_node_is_passed_over() {
        let data = text(&["node trimesh dr_DWK_wg_open1", "position 1 2 3", "verts 1", "1 1 1", "endnode"]);
        let mut mesh = TextMesh::new();
        door_load_mesh_text(&mut mesh, &door(0), &data).unwrap();
        assert_eq!(mesh, TextMesh::new());
    }

    /// The door's use index starts at -1: a dummy node without _01/_02 would write at
    /// + 0xff * 12, past the mesh.
    #[test]
    fn a_door_dummy_without_an_index_declines() {
        let data = text(&["node dummy dr_DWK_dp_closed", "position 1 2 3"]);
        assert_eq!(door_load_mesh_text(&mut TextMesh::new(), &door(0), &data), Err(Decline::UseIndex(u32::MAX)));
    }

    #[test]
    fn load_mesh_string_drops_the_last_character_without_a_newline() {
        let mut lines = Lines::new(b"ab\ncd");
        assert!(lines.next());
        assert_eq!(lines.text(0).unwrap(), b"ab");
        assert!(lines.next());
        assert_eq!(lines.text(0).unwrap(), b"c");
        assert!(!lines.next());
        // 300 characters: 255 kept, the 256th dropped, the rest the next line.
        let long: Vec<u8> = (0..300).map(|i| b'a' + (i % 26) as u8).collect();
        let mut lines = Lines::new(&long);
        assert!(lines.next());
        assert_eq!(lines.text(0).unwrap(), &long[..255]);
        assert!(lines.next());
        assert_eq!(lines.text(0).unwrap(), &long[256..299]);
    }

    /// " trimesh " is 9 characters but the door's loader steps 11: a line that ends inside the step
    /// reads the buffer past its NUL, an earlier longer line's bytes.
    #[test]
    fn the_fixed_steps_read_stale_bytes() {
        let data = text(&["xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx", "node trimesh a"]);
        let mut mesh = TextMesh::new();
        assert!(door_load_mesh_text(&mut mesh, &door(0), &data).is_ok());
        // A first line that short reads bytes nothing wrote.
        let data = text(&["node trimesh a"]);
        assert_eq!(door_load_mesh_text(&mut TextMesh::new(), &door(0), &data), Err(Decline::UnwrittenBuffer));
    }

    #[test]
    fn a_placeable_text_and_its_failures() {
        let data = text(&[
            "node trimesh plc",
            "position 1 1 1",
            "verts 1",
            "2 2 2",
            "faces 2",
            "0 0 0 0 0 0 0 9",
            "1 1 1",
            "endnode",
            "node dummy plc_pwk_use01",
            "position 3 3 3",
        ]);
        let mut mesh = TextMesh::new();
        assert_eq!(placeable_load_mesh_text(&mut mesh, &data), Ok(TextLoad { answer: 1, freed_buffer: true }));
        // The second face's material was never scanned: the array keeps the heap's bytes.
        assert_eq!(mesh.materials.clone().unwrap(), [Some(9), None]);
        assert_eq!(mesh.use_positions[0], [2.0f32, 2.0, 2.0].map(f32::to_bits));
        // A position outside a trimesh node with no use point pending answers 0.
        let data = text(&["position 1 1 1"]);
        assert_eq!(placeable_load_mesh_text(&mut TextMesh::new(), &data), Ok(TextLoad { answer: 0, freed_buffer: true }));
        // Running out of lines in a vertex block answers 0 and keeps the buffer.
        let data = text(&["node trimesh x", "verts 3", "1 1 1"]);
        assert_eq!(placeable_load_mesh_text(&mut TextMesh::new(), &data), Ok(TextLoad { answer: 0, freed_buffer: false }));
    }

    /// A negative count asks operator new for 0xffffffff bytes (the size check's `sbb`/`or`), which
    /// throws std::bad_alloc: declined. A count of 0 allocates empty arrays.
    #[test]
    fn negative_counts_decline() {
        let data = text(&["node trimesh x", "verts -1"]);
        assert_eq!(placeable_load_mesh_text(&mut TextMesh::new(), &data), Err(Decline::Allocation));
        let data = text(&["node trimesh x", "verts 0", "faces -2"]);
        assert_eq!(placeable_load_mesh_text(&mut TextMesh::new(), &data), Err(Decline::Allocation));
        let data = text(&["node trimesh x", "verts 0", "faces 0"]);
        let mut mesh = TextMesh::new();
        placeable_load_mesh_text(&mut mesh, &data).unwrap();
        assert_eq!((mesh.vertices.clone(), mesh.faces.clone(), mesh.normals), (Some(vec![]), Some(vec![]), Some(0)));
    }

    #[test]
    fn res_mdl_constructor_stores() {
        assert_eq!(ResMdl::new(), ResMdl { flag_20: 1, words: [0; 3] });
    }

    #[test]
    fn res_bwm_services_a_binary_walkmesh_once() {
        let mut res = ResBwm::new(0x1000, 136);
        assert_eq!(res.on_resource_serviced(b"BWM V1.0..."), Some(1));
        assert_eq!((res.size, res.data, res.header, res.serviced), (136, 0x1000, 0x1000, 1));
        let mut text = ResBwm::new(0x1000, 5);
        assert_eq!(text.on_resource_serviced(b"# mdl"), Some(1));
        assert_eq!(text.header, 0);
        assert_eq!(ResBwm::new(0, 0).on_resource_serviced(b""), Some(0));
        assert_eq!(is_binary(b"BWM V1"), None);
        assert_eq!(is_binary(b"BWX"), Some(false));
    }
}
