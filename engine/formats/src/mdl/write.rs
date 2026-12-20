//! Writing binary models: the reader's inverse, in either game's layout.
//!
//! The model data is laid out as the reader, and the engine's loader (InputBinary::Reset and
//! ResetMdlNode, and ), expect: the geometry and model headers, the name
//! table, the animation list, the model's node tree depth first (each node's header, its
//! part, the tables both point to, then its children), and each animation (headers, events
//! node tree). Every field the loader turns into a pointer holds an offset into the model
//! data, including the ones the reader skips: each node names its parent and its geometry
//! header (the model's at 0, or its animation's), as the game's files do. Runtime fields are
//! zero, except that each mesh gets the per-index-list slots the loader stores its index
//! buffers' handles in ( writes them through the mesh header's index-buffer
//! array, whose count must be the number of index lists).
//!
//! MDX rows go where each mesh's `mdx_offset` says, followed by the end row every mesh in the
//! game's files has (position 1e6 for skins, 1e7 otherwise), so a model read from files keeps
//! its MDX layout and the model header's MDX extent stays true.

use super::controller::SIZE as CONTROLLER_SIZE;
use super::mesh::{AABB_NODE_SIZE, ABSENT};
use super::*;

/// The end row's position for skins and for every other mesh.
const SKIN_END_ROW: f32 = 1e6;
const END_ROW: f32 = 1e7;
/// The mesh header word after the extra index list: 3 in all but 103 of KOTOR II's 61,684
/// meshes and 82 of KOTOR I's 78,421 (followed by a zero word).
const MESH_UNKNOWN: u32 = 3;
/// Node type bits that select a part, in the order the reader tests them.
const PART_BITS: [u16; 4] = [NODE_LIGHT, NODE_EMITTER, NODE_REFERENCE, NODE_MESH];
const MESH_KIND_BITS: u16 = NODE_SKIN | NODE_ANIM | NODE_DANGLY | NODE_AABB | NODE_SABER;

impl Model {
    /// The model's .mdl and .mdx bytes, laid out as `self.game`'s files are, with the
    /// function-pointer words as stored. [`Model::parse`] reads them back to an equal model.
    /// Fails on what the format can't hold or the reader would read differently: counts past
    /// a field's width, a node whose part doesn't match its type, per-vertex data that
    /// doesn't match the vertex count, broken node or AABB links.
    pub fn write(&self) -> Result<(Vec<u8>, Vec<u8>)> {
        let mut w = Writer { data: Vec::new(), game: self.game, meshes: Vec::new() };
        w.model(self)?;
        let mdx = mdx_rows(&w.meshes)?;
        let mut mdl = Vec::with_capacity(WRAPPER_SIZE + w.data.len());
        mdl.extend(0u32.to_le_bytes());
        mdl.extend(width(w.data.len(), "model data size")?.to_le_bytes());
        mdl.extend(width(mdx.len(), "MDX size")?.to_le_bytes());
        mdl.extend(w.data);
        Ok((mdl, mdx))
    }

    /// The model as `game`'s compiler would have written it: that game's layout and
    /// function-pointer words (by node type for meshes; animmesh words, unknown, are kept).
    /// Converting to KOTOR I drops the mesh fields only KOTOR II has; converting to KOTOR II
    /// sets them as its compiler does for a mesh without dirt (dirt texture and coordinate
    /// space 1, as in 58,713 of the install's 61,684 meshes).
    pub fn for_game(&self, game: Game) -> Model {
        let mut model = self.clone();
        if self.game == game {
            return model;
        }
        model.game = game;
        model.function_pointers = game.model_pointers();
        for anim in &mut model.animations {
            anim.function_pointers = game.animation_pointers();
        }
        let nodes = model.nodes.iter_mut().chain(model.animations.iter_mut().flat_map(|a| a.nodes.iter_mut()));
        for node in nodes {
            let flags = node.flags;
            if let Part::Mesh(mesh) = &mut node.part {
                if let Some(words) = game.mesh_pointers(flags) {
                    mesh.function_pointers = words;
                }
                let default_dirt = u16::from(game == Game::Kotor2);
                mesh.dirt_enabled = false;
                mesh.dirt_texture = default_dirt;
                mesh.dirt_coordinate_space = default_dirt;
                mesh.hide_in_holograms = false;
            }
        }
        model
    }
}

impl Game {
    pub const KOTOR2_TRIMESH: [u32; 2] = [0x405830, 0x405840];
    pub const KOTOR1_TRIMESH: [u32; 2] = [0x405750, 0x405760];
    pub const KOTOR2_SKIN: [u32; 2] = [0x4057f0, 0x405800];
    pub const KOTOR1_SKIN: [u32; 2] = [0x405710, 0x405720];
    pub const KOTOR2_DANGLY: [u32; 2] = [0x405820, 0x405810];
    pub const KOTOR1_DANGLY: [u32; 2] = [0x405740, 0x405730];

    fn model_pointers(self) -> [u32; 2] {
        match self {
            Game::Kotor1 => Game::KOTOR1_MODEL,
            Game::Kotor2 => Game::KOTOR2_MODEL,
        }
    }

    fn animation_pointers(self) -> [u32; 2] {
        match self {
            Game::Kotor1 => Game::KOTOR1_ANIMATION,
            Game::Kotor2 => Game::KOTOR2_ANIMATION,
        }
    }

    /// A mesh's words by node type: skins and danglies have their own, trimesh, AABB and
    /// lightsaber nodes share one pair. None for animmeshes (no file has one).
    pub(super) fn mesh_pointers(self, flags: u16) -> Option<[u32; 2]> {
        let (k1, k2) = match flags & MESH_KIND_BITS {
            NODE_SKIN => (Game::KOTOR1_SKIN, Game::KOTOR2_SKIN),
            NODE_DANGLY => (Game::KOTOR1_DANGLY, Game::KOTOR2_DANGLY),
            NODE_ANIM => return None,
            _ => (Game::KOTOR1_TRIMESH, Game::KOTOR2_TRIMESH),
        };
        Some(if self == Game::Kotor1 { k1 } else { k2 })
    }
}

/// A count or offset as the u32 the format stores, or an error naming it.
fn width(n: usize, what: &str) -> Result<u32> {
    u32::try_from(n).map_err(|_| bad(format!("MDL: {what} {n} doesn't fit in 32 bits")))
}

/// A count or index as the u16 the format stores, or an error naming it.
fn short(n: usize, what: &str) -> Result<u16> {
    u16::try_from(n).map_err(|_| bad(format!("MDL: {what} {n} doesn't fit in 16 bits")))
}

/// Model data being written. Offsets are relative to its start, as the reader's are.
struct Writer<'a> {
    data: Vec<u8>,
    game: Game,
    /// Every mesh written, for laying out the MDX afterwards.
    meshes: Vec<&'a Mesh>,
}

impl<'a> Writer<'a> {
    fn at(&self) -> Result<u32> {
        width(self.data.len(), "model data size")
    }

    fn u8(&mut self, v: u8) {
        self.data.push(v);
    }

    fn u16(&mut self, v: u16) {
        self.data.extend(v.to_le_bytes());
    }

    fn u32(&mut self, v: u32) {
        self.data.extend(v.to_le_bytes());
    }

    fn floats(&mut self, values: &[f32]) {
        for v in values {
            self.data.extend(v.to_le_bytes());
        }
    }

    fn zeros(&mut self, n: usize) {
        self.data.resize(self.data.len() + n, 0);
    }

    /// A NUL-padded name field of `len` bytes (a name filling it has no NUL, as the reader
    /// allows).
    fn name(&mut self, name: &str, len: usize) {
        let mut bytes = text::encode(name);
        bytes.resize(len, 0);
        self.data.extend(bytes);
    }

    /// A NUL-terminated string.
    fn c_string(&mut self, s: &str) {
        self.data.extend(text::encode(s));
        self.u8(0);
    }

    fn patch(&mut self, at: u32, value: u32) {
        let at = at as usize;
        self.data[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// A u32 offset field to fill in later; returns where it is.
    fn pointer(&mut self) -> Result<u32> {
        let at = self.at()?;
        self.u32(0);
        Ok(at)
    }

    /// Points the offset field at `field` here.
    fn here(&mut self, field: u32) -> Result<()> {
        let here = self.at()?;
        self.patch(field, here);
        Ok(())
    }

    /// An array definition (offset, count, capacity) whose offset is filled in later;
    /// returns where the offset is.
    fn array(&mut self, count: usize, what: &str) -> Result<u32> {
        let at = self.at()?;
        let count = width(count, what)?;
        self.u32(0);
        self.u32(count);
        self.u32(count);
        Ok(at)
    }

    /// `n` u32 slots to fill in later; returns where the first is.
    fn table(&mut self, n: usize) -> Result<u32> {
        let at = self.at()?;
        self.zeros(n * 4);
        Ok(at)
    }

    /// The geometry header shared by models and animations; returns where the root node's
    /// offset goes.
    fn geometry(&mut self, pointers: [u32; 2], name: &str, node_count: u32, kind: u8) -> Result<u32> {
        self.u32(pointers[0]);
        self.u32(pointers[1]);
        self.name(name, 32);
        let root = self.pointer()?;
        self.u32(node_count);
        self.zeros(24); // two runtime arrays
        self.u32(0); // reference count, kept at run time
        self.u8(kind);
        self.zeros(3);
        Ok(root)
    }

    fn model(&mut self, m: &'a Model) -> Result<()> {
        let root = self.geometry(m.function_pointers, &m.name, m.node_count, MODEL_GEOMETRY)?;
        self.u8(m.classification);
        self.u8(m.subclassification);
        self.u8(m.unknown);
        self.u8(u8::from(m.affected_by_fog));
        self.u32(m.child_model_count);
        let animations = self.array(m.animations.len(), "animation count")?;
        self.u32(0); // supermodel, resolved at run time
        self.floats(&m.bounding_box[0]);
        self.floats(&m.bounding_box[1]);
        self.floats(&[m.radius, m.animation_scale]);
        self.name(m.supermodel.as_deref().unwrap_or("NULL"), 32);
        let head_root = self.pointer()?;
        self.u32(m.mdx_offset);
        self.u32(m.mdx_size);
        self.u32(0); // the MDX's address, at run time
        let names = self.array(m.names.len(), "name count")?;

        self.here(names)?;
        let table = self.table(m.names.len())?;
        for (i, name) in m.names.iter().enumerate() {
            self.here(table + 4 * i as u32)?;
            self.c_string(name);
        }
        self.here(animations)?;
        let list = self.table(m.animations.len())?;

        if m.nodes.is_empty() {
            return Err(bad("MDL: a model needs a root node"));
        }
        let mut offsets = vec![0; m.nodes.len()];
        let root_at = self.node(&m.nodes, 0, 0, 0, 0, &mut offsets).map_err(|e| bad(format!("{}: {e}", m.name)))?;
        self.patch(root, root_at);
        if let Some(head) = m.head_root {
            let at = offsets.get(head).copied().filter(|&o| o != 0);
            self.patch(head_root, at.ok_or_else(|| bad(format!("MDL: head root {head} is not a node of the model")))?);
        }
        for (i, anim) in m.animations.iter().enumerate() {
            let at = self.animation(anim).map_err(|e| bad(format!("animation {}: {e}", anim.name)))?;
            self.patch(list + 4 * i as u32, at);
        }
        Ok(())
    }

    fn animation(&mut self, a: &'a Animation) -> Result<u32> {
        let at = self.at()?;
        let root = self.geometry(a.function_pointers, &a.name, a.node_count, ANIMATION_GEOMETRY)?;
        self.floats(&[a.length, a.transition]);
        self.name(&a.root, 32);
        let events = self.array(a.events.len(), "event count")?;
        self.zeros(4);
        self.here(events)?;
        for event in &a.events {
            self.floats(&[event.time]);
            self.name(&event.name, 32);
        }
        if a.nodes.is_empty() {
            return Err(bad("MDL: an animation needs a root node"));
        }
        let mut offsets = vec![0; a.nodes.len()];
        let root_at = self.node(&a.nodes, 0, 0, at, 0, &mut offsets)?;
        self.patch(root, root_at);
        Ok(at)
    }

    /// Node `index` of `nodes` and, after it, its subtree; returns its offset. `offsets`
    /// records each node's, which also catches a node reached twice.
    fn node(&mut self, nodes: &'a [Node], index: usize, parent: u32, geometry: u32, depth: usize, offsets: &mut [u32]) -> Result<u32> {
        if depth > MAX_DEPTH {
            return Err(bad(format!("MDL: node tree deeper than {MAX_DEPTH}")));
        }
        let node = nodes.get(index).ok_or_else(|| bad(format!("MDL: child {index} is past the {} nodes", nodes.len())))?;
        if offsets[index] != 0 {
            return Err(bad(format!("MDL: node {} is reached twice", node.name)));
        }
        let at = self.at()?;
        offsets[index] = at;
        self.u16(node.flags);
        self.u16(node.supernode);
        self.u16(node.name_index);
        self.u16(0);
        self.u32(geometry);
        self.u32(parent);
        self.floats(&node.position);
        self.floats(&node.orientation);
        let children = self.array(node.children.len(), "child count")?;
        let (records, words) = controller_tables(&node.controllers).map_err(|e| bad(format!("{}: {e}", node.name)))?;
        let controllers = self.array(node.controllers.len(), "controller count")?;
        let values = self.array(words.len(), "controller data size")?;

        self.part(node).map_err(|e| bad(format!("{}: {e}", node.name)))?;
        self.here(controllers)?;
        for record in &records {
            self.data.extend(record);
        }
        self.here(values)?;
        for word in words {
            self.u32(word);
        }
        self.here(children)?;
        let table = self.table(node.children.len())?;
        for (i, &child) in node.children.iter().enumerate() {
            let child_at = self.node(nodes, child, at, geometry, depth + 1, offsets)?;
            self.patch(table + 4 * i as u32, child_at);
        }
        Ok(at)
    }

    /// The part the node's type adds, right after its header, then the part's tables.
    fn part(&mut self, node: &'a Node) -> Result<()> {
        let selected = PART_BITS.iter().find(|&&bit| node.flags & bit != 0).copied();
        let matches = match &node.part {
            Part::None => selected.is_none(),
            Part::Light(_) => selected == Some(NODE_LIGHT),
            Part::Emitter(_) => selected == Some(NODE_EMITTER),
            Part::Reference(_) => selected == Some(NODE_REFERENCE),
            Part::Mesh(_) => selected == Some(NODE_MESH),
        };
        if !matches {
            return Err(bad(format!("MDL: node type {:#x} doesn't match its part", node.flags)));
        }
        match &node.part {
            Part::None => Ok(()),
            Part::Light(light) => self.light(light),
            Part::Emitter(emitter) => {
                self.emitter(emitter);
                Ok(())
            }
            Part::Reference(reference) => {
                self.name(&reference.model, 32);
                self.u32(reference.reattachable);
                Ok(())
            }
            Part::Mesh(mesh) => self.mesh(node.flags, mesh),
        }
    }

    fn light(&mut self, light: &Light) -> Result<()> {
        self.floats(&[light.flare_radius]);
        self.zeros(12); // an array no loader reads; empty in every file
        let sizes = self.array(light.flare_sizes.len(), "flare count")?;
        let positions = self.array(light.flare_positions.len(), "flare count")?;
        let shifts = self.array(light.flare_color_shifts.len(), "flare count")?;
        let textures = self.array(light.flare_textures.len(), "flare count")?;
        for v in [
            light.priority,
            light.ambient_only,
            light.dynamic_type,
            light.affect_dynamic,
            light.shadow,
            light.generate_flare,
            light.fading,
        ] {
            self.u32(v);
        }
        self.here(sizes)?;
        self.floats(&light.flare_sizes);
        self.here(positions)?;
        self.floats(&light.flare_positions);
        self.here(shifts)?;
        for shift in &light.flare_color_shifts {
            self.floats(shift);
        }
        self.here(textures)?;
        let table = self.table(light.flare_textures.len())?;
        for (i, texture) in light.flare_textures.iter().enumerate() {
            self.here(table + 4 * i as u32)?;
            self.c_string(texture);
        }
        Ok(())
    }

    fn emitter(&mut self, e: &Emitter) {
        self.floats(&[e.dead_space, e.blast_radius, e.blast_length]);
        for v in [e.branch_count, e.control_point_smoothing, e.x_grid, e.y_grid, e.spawn_type] {
            self.u32(v);
        }
        for name in [&e.update, &e.render, &e.blend, &e.texture] {
            self.name(name, 32);
        }
        self.name(&e.chunk_name, 16);
        self.u32(e.two_sided_texture);
        self.u32(e.looping);
        self.u16(e.render_order);
        self.u8(u8::from(e.frame_blending));
        self.name(&e.depth_texture, 32);
        self.u8(0);
        self.u32(e.flags);
    }

    fn mesh(&mut self, flags: u16, mesh: &'a Mesh) -> Result<()> {
        let kind_matches = matches!(
            (flags & MESH_KIND_BITS, &mesh.kind),
            (0, MeshKind::TriMesh)
                | (NODE_SKIN, MeshKind::Skin(_))
                | (NODE_ANIM, MeshKind::AnimMesh(_))
                | (NODE_DANGLY, MeshKind::Dangly(_))
                | (NODE_AABB, MeshKind::Aabb(_))
                | (NODE_SABER, MeshKind::Lightsaber(_))
        );
        if !kind_matches {
            return Err(bad(format!("MDL: mesh type bits {:#x} don't match the mesh's kind", flags & MESH_KIND_BITS)));
        }
        let count = mesh.vertices.len();
        let vertex_count = short(count, "vertex count")?;
        let lists = mesh.index_lists.len();

        self.u32(mesh.function_pointers[0]);
        self.u32(mesh.function_pointers[1]);
        let faces = self.array(mesh.faces.len(), "face count")?;
        self.floats(&mesh.bounding_box[0]);
        self.floats(&mesh.bounding_box[1]);
        self.floats(&[mesh.radius]);
        self.floats(&mesh.average);
        self.floats(&mesh.diffuse);
        self.floats(&mesh.ambient);
        self.u32(mesh.transparency_hint);
        self.name(&mesh.textures[0], 32);
        self.name(&mesh.textures[1], 32);
        self.zeros(24); // vertex indices and left-over faces: runtime, empty in every file
        let counts = self.array(lists, "index list count")?;
        let offsets = self.array(lists, "index list count")?;
        let buffers = self.array(lists, "index list count")?;
        self.u32(0); // the extra index list (marker -1: none, as in every file)
        self.u32(ABSENT);
        self.u32(0);
        self.u32(MESH_UNKNOWN);
        self.u32(0);
        self.u32(u32::from(mesh.animate_uv));
        self.floats(&mesh.uv_direction);
        self.floats(&[mesh.uv_jitter, mesh.uv_jitter_speed]);
        let layout = &mesh.layout;
        self.u32(layout.stride);
        self.u32(layout.flags);
        for offset in [layout.position, layout.normal, layout.color].into_iter().chain(layout.uv).chain(layout.tangent) {
            self.u32(offset.unwrap_or(ABSENT));
        }
        self.u16(vertex_count);
        self.u16(mesh.texture_count);
        for flag in [mesh.lightmapped, mesh.rotate_texture, mesh.background_geometry, mesh.shadow, mesh.beaming, mesh.render] {
            self.u8(u8::from(flag));
        }
        match self.game {
            Game::Kotor2 => {
                self.u8(u8::from(mesh.dirt_enabled));
                self.u8(0);
                self.u16(mesh.dirt_texture);
                self.u16(mesh.dirt_coordinate_space);
                self.u8(u8::from(mesh.hide_in_holograms));
                self.zeros(3);
            }
            Game::Kotor1 => self.zeros(2),
        }
        self.floats(&[mesh.total_area]);
        self.u32(0);
        self.u32(mesh.mdx_offset);
        let vertices = self.pointer()?;

        let kind = self.mesh_kind(&mesh.kind, count)?;

        self.here(faces)?;
        for face in &mesh.faces {
            self.floats(&face.normal);
            self.floats(&[face.distance]);
            self.u32(face.material);
            for v in face.adjacent.iter().chain(&face.vertices) {
                self.u16(*v);
            }
        }
        self.here(counts)?;
        for list in &mesh.index_lists {
            self.u32(width(list.len(), "index count")?);
        }
        self.here(offsets)?;
        let list_offsets = self.table(lists)?;
        self.here(buffers)?;
        self.table(lists)?; // the loader's index buffer slots
        self.here(vertices)?;
        for v in &mesh.vertices {
            self.floats(v);
        }
        for (i, list) in mesh.index_lists.iter().enumerate() {
            self.here(list_offsets + 4 * i as u32)?;
            for &index in list {
                self.u16(index);
            }
            self.zeros(self.data.len().wrapping_neg() & 3);
        }
        self.mesh_kind_tables(&mesh.kind, kind)?;
        self.meshes.push(mesh);
        Ok(())
    }

    /// The fixed part a skin, animmesh, dangly, AABB or lightsaber adds after the mesh
    /// header; returns where its tables' offsets go.
    fn mesh_kind(&mut self, kind: &MeshKind, count: usize) -> Result<Vec<u32>> {
        let check = |n: usize, what: &str| {
            if n == count { Ok(()) } else { Err(bad(format!("MDL: {n} {what} for {count} vertices"))) }
        };
        Ok(match kind {
            MeshKind::TriMesh => Vec::new(),
            MeshKind::Skin(skin) => {
                self.zeros(12); // the bone weights, at run time
                self.u32(skin.weights_offset.unwrap_or(ABSENT));
                self.u32(skin.indices_offset.unwrap_or(ABSENT));
                let bone_map = self.pointer()?;
                self.u32(width(skin.bone_map.len(), "bone map size")?);
                let qbones = self.array(skin.qbones.len(), "bone count")?;
                let tbones = self.array(skin.tbones.len(), "bone count")?;
                let constants = self.array(skin.bone_constants.len(), "bone count")?;
                for bone in skin.bones {
                    self.u16(bone);
                }
                self.zeros(4);
                vec![bone_map, qbones, tbones, constants]
            }
            MeshKind::AnimMesh(anim) => {
                self.floats(&[anim.sample_period]);
                let fields = [
                    self.array(anim.vertex_sets.len(), "animmesh set size")?,
                    self.array(anim.uv_sets.len(), "animmesh set size")?,
                    self.array(anim.normal_sets.len(), "animmesh set size")?,
                ];
                self.zeros(16);
                fields.to_vec()
            }
            MeshKind::Dangly(dangly) => {
                check(dangly.positions.len(), "dangly positions")?;
                let constraints = self.array(dangly.constraints.len(), "constraint count")?;
                self.floats(&[dangly.displacement, dangly.tightness, dangly.period]);
                vec![constraints, self.pointer()?]
            }
            MeshKind::Aabb(tree) => {
                if tree.is_empty() {
                    return Err(bad("MDL: an AABB mesh needs a tree"));
                }
                vec![self.pointer()?]
            }
            MeshKind::Lightsaber(saber) => {
                check(saber.positions.len(), "lightsaber positions")?;
                check(saber.uvs.len(), "lightsaber texture coordinates")?;
                check(saber.normals.len(), "lightsaber normals")?;
                let fields = vec![self.pointer()?, self.pointer()?, self.pointer()?];
                self.zeros(8); // the blade's vertex buffers, at run time
                fields
            }
        })
    }

    fn mesh_kind_tables(&mut self, kind: &MeshKind, fields: Vec<u32>) -> Result<()> {
        match kind {
            MeshKind::TriMesh => {}
            MeshKind::Skin(skin) => {
                self.here(fields[0])?;
                self.floats(&skin.bone_map);
                self.here(fields[1])?;
                for q in &skin.qbones {
                    self.floats(q);
                }
                self.here(fields[2])?;
                for t in &skin.tbones {
                    self.floats(t);
                }
                self.here(fields[3])?;
                for &c in &skin.bone_constants {
                    self.u32(c);
                }
            }
            MeshKind::AnimMesh(anim) => {
                for (field, set) in fields.into_iter().zip([&anim.vertex_sets, &anim.uv_sets, &anim.normal_sets]) {
                    self.here(field)?;
                    for v in set {
                        self.floats(v);
                    }
                }
            }
            MeshKind::Dangly(dangly) => {
                self.here(fields[0])?;
                self.floats(&dangly.constraints);
                self.here(fields[1])?;
                for p in &dangly.positions {
                    self.floats(p);
                }
            }
            MeshKind::Aabb(tree) => {
                self.here(fields[0])?;
                let base = self.at()?;
                let node_at = |i: usize| -> Result<u32> {
                    if i < tree.len() {
                        Ok(base + width(i * AABB_NODE_SIZE, "AABB tree size")?)
                    } else {
                        Err(bad(format!("MDL: AABB child {i} is past the {} nodes", tree.len())))
                    }
                };
                for node in tree {
                    self.floats(&node.min);
                    self.floats(&node.max);
                    for child in node.children {
                        let at = child.map(node_at).transpose()?;
                        self.u32(at.unwrap_or(0));
                    }
                    self.u32(node.face as u32);
                    self.u32(node.split_axis);
                }
            }
            MeshKind::Lightsaber(saber) => {
                self.here(fields[0])?;
                for p in &saber.positions {
                    self.floats(p);
                }
                self.here(fields[1])?;
                for uv in &saber.uvs {
                    self.floats(uv);
                }
                self.here(fields[2])?;
                for n in &saber.normals {
                    self.floats(n);
                }
            }
        }
        Ok(())
    }
}

/// The controller records and the data words they index: each controller's times, then its
/// values (packed orientation keys as stored when they still unpack to the values, else
/// packed from them).
fn controller_tables(controllers: &[Controller]) -> Result<(Vec<[u8; CONTROLLER_SIZE]>, Vec<u32>)> {
    let mut records = Vec::with_capacity(controllers.len());
    let mut words: Vec<u32> = Vec::new();
    for c in controllers {
        let rows = c.times.len();
        if c.values.len() != rows * c.width() {
            return Err(bad(format!("MDL: controller {} has {} values for {rows} keys of {}", c.kind, c.values.len(), c.width())));
        }
        let time_index = short(words.len(), "controller data index")?;
        words.extend(c.times.iter().map(|t| t.to_bits()));
        let data_index = short(words.len(), "controller data index")?;
        if c.is_packed() {
            let unpacked = c.packed_words.iter().flat_map(|&w| unpack_quaternion(w)).map(f32::to_bits);
            if c.packed_words.len() == rows && unpacked.eq(c.values.iter().map(|v| v.to_bits())) {
                words.extend(&c.packed_words);
            } else {
                words.extend((0..rows).map(|i| {
                    let k = c.key(i);
                    pack_quaternion([k[0], k[1], k[2], k[3]])
                }));
            }
        } else {
            words.extend(c.values.iter().map(|v| v.to_bits()));
        }
        let mut record = [0; CONTROLLER_SIZE];
        record[0..4].copy_from_slice(&c.kind.to_le_bytes());
        record[4..6].copy_from_slice(&c.target.to_le_bytes());
        record[6..8].copy_from_slice(&short(rows, "controller key count")?.to_le_bytes());
        record[8..10].copy_from_slice(&time_index.to_le_bytes());
        record[10..12].copy_from_slice(&data_index.to_le_bytes());
        record[12] = c.columns;
        records.push(record);
    }
    Ok((records, words))
}

/// The MDX: each mesh's rows at its `mdx_offset`, then its end row.
fn mdx_rows(meshes: &[&Mesh]) -> Result<Vec<u8>> {
    let mut mdx = Vec::new();
    let mut placed = Vec::new();
    for &mesh in meshes {
        let count = mesh.vertices.len();
        let layout = &mesh.layout;
        let skin = match &mesh.kind {
            MeshKind::Skin(skin) => Some(skin),
            _ => None,
        };
        let (weights, indices) = skin.map_or((None, None), |s| (s.weights_offset, s.indices_offset));
        let mut offsets = [layout.position, layout.normal, layout.color, weights, indices].into_iter().chain(layout.uv).chain(layout.tangent);
        // The reader's rule: no rows without vertices or without any attribute.
        if count == 0 || offsets.all(|o| o.is_none()) {
            continue;
        }
        let stride = layout.stride as usize;
        if stride == 0 {
            return Err(bad("MDL: MDX rows have attributes but no size"));
        }
        let start = mesh.mdx_offset as usize;
        let end = count
            .checked_add(1)
            .and_then(|rows| rows.checked_mul(stride))
            .and_then(|size| size.checked_add(start))
            .ok_or_else(|| bad("MDL: MDX rows too large"))?;
        mdx.resize(mdx.len().max(end), 0);
        placed.push((mesh, start, skin));
    }
    // End rows first: a mesh's rows win over another's end row if a file overlaps them.
    for &(mesh, start, skin) in &placed {
        if let Some(position) = mesh.layout.position {
            let marker = if skin.is_some() { SKIN_END_ROW } else { END_ROW };
            let row = start + mesh.vertices.len() * mesh.layout.stride as usize;
            put(&mut mdx, row, mesh.layout.stride as usize, position, &[marker; 3])?;
        }
    }
    for (mesh, start, skin) in placed {
        let count = mesh.vertices.len();
        let stride = mesh.layout.stride as usize;
        let data = &mesh.vertex_data;
        let mut column = |offset: Option<u32>, values: Vec<&[f32]>, what: &str| -> Result<()> {
            let Some(offset) = offset else { return Ok(()) };
            if values.len() != count {
                return Err(bad(format!("MDL: {} {what} for {count} vertices", values.len())));
            }
            for (i, v) in values.into_iter().enumerate() {
                put(&mut mdx, start + i * stride, stride, offset, v)?;
            }
            Ok(())
        };
        let layout = &mesh.layout;
        column(layout.position, data.positions.iter().map(|v| v.as_slice()).collect(), "MDX positions")?;
        column(layout.normal, data.normals.iter().map(|v| v.as_slice()).collect(), "normals")?;
        column(layout.color, data.colors.iter().map(|v| v.as_slice()).collect(), "colours")?;
        for k in 0..4 {
            column(layout.uv[k], data.uvs[k].iter().map(|v| v.as_slice()).collect(), "texture coordinates")?;
            column(layout.tangent[k], data.tangent_spaces[k].iter().map(|v| v.as_flattened()).collect(), "tangent spaces")?;
        }
        if let Some(skin) = skin {
            column(skin.weights_offset, data.bone_weights.iter().map(|v| v.as_slice()).collect(), "bone weights")?;
            column(skin.indices_offset, data.bone_indices.iter().map(|v| v.as_slice()).collect(), "bone indices")?;
        }
    }
    Ok(mdx)
}

/// Floats at byte `offset` of the `stride`-byte row at `row`, which must hold them.
fn put(mdx: &mut [u8], row: usize, stride: usize, offset: u32, values: &[f32]) -> Result<()> {
    let offset = offset as usize;
    if offset.checked_add(4 * values.len()).is_none_or(|end| end > stride) {
        return Err(bad(format!("MDL: MDX attribute at {offset} runs past the {stride}-byte row")));
    }
    let at = row + offset;
    let target = mdx.get_mut(at..at + 4 * values.len()).ok_or_else(|| bad("MDL: MDX row past the rows laid out"))?;
    for (bytes, v) in target.as_chunks_mut::<4>().0.iter_mut().zip(values) {
        bytes.copy_from_slice(&v.to_le_bytes());
    }
    Ok(())
}
