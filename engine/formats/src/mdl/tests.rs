use super::*;

/// Little-endian bytes, with offsets patched in once their targets are written.
#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn at(&self) -> u32 {
        self.0.len() as u32
    }

    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }

    fn u16(&mut self, v: u16) {
        self.0.extend(v.to_le_bytes());
    }

    fn u32(&mut self, v: u32) {
        self.0.extend(v.to_le_bytes());
    }

    fn floats(&mut self, values: &[f32]) {
        for v in values {
            self.0.extend(v.to_le_bytes());
        }
    }

    fn name(&mut self, name: &str, len: usize) {
        let start = self.0.len();
        self.0.extend(name.bytes());
        self.0.resize(start + len, 0);
    }

    /// An array definition whose offset is patched later; returns where the offset goes.
    fn array(&mut self, count: u32) -> u32 {
        let at = self.at();
        self.u32(0);
        self.u32(count);
        self.u32(count);
        at
    }

    fn patch(&mut self, at: u32, value: u32) {
        self.0[at as usize..at as usize + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// Patches the word at `at` to point here.
    fn here(&mut self, at: u32) {
        let here = self.at();
        self.patch(at, here);
    }

    /// A node header; returns where its children, controller and data offsets go.
    fn node(&mut self, flags: u16, name: u16, parent: u32, position: Vec3, orientation: Quat, counts: [u32; 3]) -> [u32; 3] {
        self.u16(flags);
        self.u16(name);
        self.u16(name);
        self.u16(0);
        self.u32(0);
        self.u32(parent);
        self.floats(&position);
        self.floats(&orientation);
        counts.map(|count| self.array(count))
    }

    /// A controller (16 bytes).
    fn controller(&mut self, kind: u32, target: u16, rows: u16, time: u16, data: u16, columns: u8) {
        self.u32(kind);
        self.u16(target);
        self.u16(rows);
        self.u16(time);
        self.u16(data);
        self.u8(columns);
        self.0.extend([0xcd; 3]);
    }
}

const SQRT_HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Packed orientation keys: no rotation, and about 90 degrees around z.
const PACKED_IDENTITY: u32 = 1023 | 1023 << 11 | 511 << 22;
const PACKED_QUARTER_Z: u32 = 1023 | 1023 << 11 | 872 << 22;

/// The sample model in KOTOR II's layout, for the ASCII reader's round trip (ascii_tests.rs).
pub(super) fn sample_for_ascii() -> (Vec<u8>, Vec<u8>) {
    sample(Game::Kotor2)
}

/// A model "box" laid out as `game`'s compiler lays it out: a root dummy with a position
/// key, a square trimesh child "plane" (turned 90 degrees around z) with its MDX rows, and
/// an animation "spin" with an event, a Bezier position key on the root, packed orientation
/// keys on the plane, and a node "gone" the model lacks.
fn sample(game: Game) -> (Vec<u8>, Vec<u8>) {
    let mut d = Bytes::default();
    let pointers = match game {
        Game::Kotor1 => (Game::KOTOR1_MODEL, Game::KOTOR1_ANIMATION, [0x405750, 0x405760]),
        Game::Kotor2 => (Game::KOTOR2_MODEL, Game::KOTOR2_ANIMATION, [0x405830, 0x405840]),
    };

    // Geometry and model headers.
    d.u32(pointers.0[0]);
    d.u32(pointers.0[1]);
    d.name("box", 32);
    let root_at = d.at();
    d.u32(0);
    d.u32(2);
    d.0.extend([0; 28]);
    d.u8(MODEL_GEOMETRY);
    d.0.extend([0; 3]);
    d.0.extend([4, 0, 0, 1]);
    d.u32(0);
    let animations_at = d.array(1);
    d.u32(0);
    d.floats(&[-1.0, -1.0, 0.0, 1.0, 1.0, 2.0, 2.0, 1.0]);
    d.name("NULL", 32);
    let head_root_at = d.at();
    d.u32(0);
    d.u32(0);
    d.u32(5 * 32);
    d.u32(0);
    let names_at = d.array(3);

    d.here(names_at);
    let table = d.at();
    d.0.extend([0; 12]);
    for (i, name) in ["box", "plane", "gone"].iter().enumerate() {
        d.here(table + 4 * i as u32);
        d.name(name, name.len() + 1);
    }

    // The root, with a position key.
    let root = d.at();
    d.patch(root_at, root);
    d.patch(head_root_at, root);
    let [children, controllers, data] = d.node(NODE_HEADER, 0, 0, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 0.0], [1, 1, 4]);
    d.here(controllers);
    d.controller(Controller::POSITION, 0xffff, 1, 0, 1, 3);
    d.here(data);
    d.floats(&[0.0, 0.0, 0.0, 1.0]);
    d.here(children);
    let children = d.at();
    d.u32(0);

    // The plane: node and mesh headers.
    let plane = d.at();
    d.patch(children, plane);
    let [children, controllers, data] =
        d.node(NODE_HEADER | NODE_MESH, 1, root, [1.0, 0.0, 0.0], [SQRT_HALF, 0.0, 0.0, SQRT_HALF], [0, 0, 0]);
    for at in [children, controllers, data] {
        d.here(at);
    }
    d.u32(pointers.2[0]);
    d.u32(pointers.2[1]);
    let faces_at = d.array(2);
    d.floats(&[-1.0, -1.0, 0.0, 1.0, 1.0, 0.0, 1.5, 0.0, 0.0, 0.0, 0.8, 0.8, 0.8, 0.2, 0.2, 0.2]);
    d.u32(0);
    d.name("tex", 32);
    d.name("", 32);
    d.array(0);
    d.array(0);
    let counts_at = d.array(1);
    let offsets_at = d.array(1);
    let buffers_at = d.array(1);
    d.u32(u32::MAX);
    d.u32(u32::MAX);
    d.u32(0);
    d.u32(3);
    d.u32(0);
    d.u32(0);
    d.floats(&[0.0; 4]);
    d.u32(32);
    d.u32(0x23);
    for offset in [0, 12, u32::MAX, 24].into_iter().chain([u32::MAX; 7]) {
        d.u32(offset);
    }
    d.u16(4);
    d.u16(1);
    d.0.extend([0, 0, 0, 1, 0, 1]);
    match game {
        Game::Kotor1 => d.0.extend([0; 2]),
        Game::Kotor2 => {
            d.0.extend([1, 0]);
            d.u16(7);
            d.u16(1);
            d.0.extend([1, 0, 0, 0]);
        }
    }
    d.floats(&[4.0]);
    d.u32(0);
    d.u32(0);
    let vertices_at = d.at();
    d.u32(0);
    let vertices = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]];

    d.here(faces_at);
    for (corners, neighbours) in [([0, 1, 2], [0xffff, 0xffff, 1]), ([0, 2, 3], [0, 0xffff, 0xffff])] {
        d.floats(&[0.0, 0.0, 1.0, 0.0]);
        d.u32(5);
        for v in neighbours {
            d.u16(v);
        }
        for v in corners {
            d.u16(v);
        }
    }
    d.here(vertices_at);
    for v in &vertices {
        d.floats(v);
    }
    d.here(counts_at);
    d.u32(6);
    d.here(buffers_at);
    d.u32(99);
    d.here(offsets_at);
    let list_at = d.at();
    d.u32(0);
    d.here(list_at);
    for v in [0, 1, 2, 0, 2, 3] {
        d.u16(v);
    }

    // The animation.
    d.here(animations_at);
    let list = d.at();
    d.u32(0);
    let anim = d.at();
    d.patch(list, anim);
    d.u32(pointers.1[0]);
    d.u32(pointers.1[1]);
    d.name("spin", 32);
    let anim_root_at = d.at();
    d.u32(0);
    d.u32(3);
    d.0.extend([0; 28]);
    d.u8(ANIMATION_GEOMETRY);
    d.0.extend([0; 3]);
    d.floats(&[1.0, 0.25]);
    d.name("box", 32);
    let events_at = d.array(1);
    d.u32(0);
    d.here(events_at);
    d.floats(&[0.5]);
    d.name("hit", 32);

    let anim_root = d.at();
    d.patch(anim_root_at, anim_root);
    let [children, controllers, data] = d.node(NODE_HEADER, 0, 0, [0.0; 3], [1.0, 0.0, 0.0, 0.0], [2, 1, 20]);
    d.here(controllers);
    d.controller(Controller::POSITION, 0x10, 2, 0, 2, 0x13);
    d.here(data);
    d.floats(&[0.0, 1.0]);
    d.floats(&(0..18).map(|i| i as f32).collect::<Vec<_>>());
    d.here(children);
    let children = d.at();
    d.u32(0);
    d.u32(0);
    let animated_plane = d.at();
    d.patch(children, animated_plane);
    let [grandchildren, controllers, data] = d.node(NODE_HEADER, 1, anim_root, [0.0; 3], [1.0, 0.0, 0.0, 0.0], [0, 1, 4]);
    d.here(grandchildren);
    d.here(controllers);
    d.controller(Controller::ORIENTATION, 0x1c, 2, 0, 2, 2);
    d.here(data);
    d.floats(&[0.0, 1.0]);
    d.u32(PACKED_IDENTITY);
    d.u32(PACKED_QUARTER_Z);
    let gone = d.at();
    d.patch(children + 4, gone);
    for at in d.node(NODE_HEADER, 2, anim_root, [0.0; 3], [1.0, 0.0, 0.0, 0.0], [0, 0, 0]) {
        d.here(at);
    }

    // The MDX: position, normal and uv per vertex, then the 1e7 row.
    let mut x = Bytes::default();
    for v in &vertices {
        x.floats(v);
        x.floats(&[0.0, 0.0, 1.0, (v[0] + 1.0) / 2.0, (v[1] + 1.0) / 2.0]);
    }
    x.floats(&[1e7, 1e7, 1e7, 0.0, 0.0, 0.0, 0.0, 0.0]);

    let mut mdl = Bytes::default();
    mdl.u32(0);
    mdl.u32(d.0.len() as u32);
    mdl.u32(x.0.len() as u32);
    mdl.0.extend(&d.0);
    (mdl.0, x.0)
}

fn close(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3)
}

#[test]
fn reads_a_model() {
    let (mdl, mdx) = sample(Game::Kotor2);
    let model = Model::parse(&mdl, &mdx).unwrap();
    assert_eq!(model.game, Game::Kotor2);
    assert_eq!((model.name.as_str(), model.classification, model.affected_by_fog), ("box", 4, true));
    assert_eq!(model.supermodel, None);
    assert_eq!(model.head_root, Some(0));
    assert_eq!(model.names, ["box", "plane", "gone"]);
    assert_eq!(model.nodes.len(), 2);
    assert_eq!(model.walk(), [(0, 0), (1, 1)]);

    let root = &model.nodes[0];
    assert_eq!((root.type_name(), root.children.as_slice(), root.parent), ("dummy", &[1][..], None));
    let position = root.controller(Controller::POSITION).unwrap();
    assert_eq!((position.times.as_slice(), position.key(0)), (&[0.0][..], &[0.0, 0.0, 1.0][..]));

    let plane = &model.nodes[1];
    assert_eq!((plane.name.as_str(), plane.type_name(), plane.parent), ("plane", "trimesh", Some(0)));
    let mesh = plane.mesh().unwrap();
    assert_eq!(mesh.textures, ["tex".to_string(), String::new()]);
    assert_eq!(mesh.faces.len(), 2);
    assert_eq!(mesh.faces[1].vertices, [0, 2, 3]);
    assert_eq!(mesh.faces[0].adjacent, [0xffff, 0xffff, 1]);
    assert_eq!(mesh.index_lists, [vec![0, 1, 2, 0, 2, 3]]);
    assert_eq!((mesh.shadow, mesh.render, mesh.lightmapped), (true, true, false));
    assert_eq!((mesh.dirt_enabled, mesh.dirt_texture, mesh.dirt_coordinate_space, mesh.hide_in_holograms), (true, 7, 1, true));
    assert_eq!(mesh.total_area, 4.0);
    assert_eq!(mesh.layout.implied_flags(), mesh.layout.flags);
    assert_eq!(mesh.vertex_data.positions, mesh.vertices);
    assert_eq!(mesh.vertex_data.normals, [[0.0, 0.0, 1.0]; 4]);
    assert_eq!(mesh.vertex_data.uvs[0][2], [1.0, 1.0]);
    assert!(mesh.vertex_data.uvs[1].is_empty() && mesh.vertex_data.colors.is_empty());
    assert!(model.check().is_empty());

    let anim = &model.animations[0];
    assert_eq!((anim.name.as_str(), anim.length, anim.transition, anim.root.as_str()), ("spin", 1.0, 0.25, "box"));
    assert_eq!(anim.events, [Event { time: 0.5, name: "hit".into() }]);
    assert_eq!(anim.nodes.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), ["box", "plane", "gone"]);
    let bezier = &anim.nodes[0].controllers[0];
    assert!(bezier.is_bezier() && bezier.width() == 9 && bezier.key(1)[0] == 9.0);
    let turn = anim.nodes[1].controller(Controller::ORIENTATION).unwrap();
    assert!(turn.is_packed() && turn.target == 0x1c && turn.keys() == 2);
    assert!(close(turn.key(0), &[0.0, 0.0, 0.0, 1.0]));
    assert!(close(turn.key(1), &[0.0, 0.0, SQRT_HALF, SQRT_HALF]));
    assert_eq!(model.unmatched_animation_nodes(), [("spin", "gone")]);
}

#[test]
fn reads_kotor1_layout() {
    let (mdl, mdx) = sample(Game::Kotor1);
    let model = Model::parse(&mdl, &mdx).unwrap();
    assert_eq!(model.game, Game::Kotor1);
    let mesh = model.nodes[1].mesh().unwrap();
    assert_eq!(mesh.index_lists, [vec![0, 1, 2, 0, 2, 3]]);
    assert_eq!(mesh.vertex_data.positions, mesh.vertices);
    assert_eq!((mesh.total_area, mesh.dirt_enabled), (4.0, false));
    let kotor2 = Model::parse(&sample(Game::Kotor2).0, &mdx).unwrap();
    assert_eq!(mesh.vertices, kotor2.nodes[1].mesh().unwrap().vertices);
}

#[test]
fn node_transforms_compose_parents() {
    let (mdl, mdx) = sample(Game::Kotor2);
    let model = Model::parse(&mdl, &mdx).unwrap();
    let to_model = model.node_transform(1);
    // (1, 0, 0) turned 90 degrees around z, moved by the plane's (1, 0, 0) and the root's (0, 0, 1).
    assert!(close(&transform_point(&to_model, [1.0, 0.0, 0.0]), &[1.0, 1.0, 1.0]));
    assert!(close(&transform_direction(&to_model, [1.0, 0.0, 0.0]), &[0.0, 1.0, 0.0]));
}

#[test]
fn unpacks_quaternions_as_the_engine_does() {
    assert_eq!(unpack_quaternion(PACKED_IDENTITY), [0.0, 0.0, 0.0, 1.0]);
    // x at its maximum is already a unit vector: w is 0.
    assert_eq!(unpack_quaternion(2046 | 1023 << 11 | 511 << 22), [1.0, 0.0, 0.0, 0.0]);
    // x and y both at their maxima are normalized.
    assert!(close(&unpack_quaternion(2046 | 2046 << 11 | 511 << 22), &[SQRT_HALF, SQRT_HALF, 0.0, 0.0]));
}

#[test]
fn rejects_malformed_models() {
    let (mut mdl, mdx) = sample(Game::Kotor2);
    assert!(Model::parse(b"newmodel box\r\n", &[]).is_err());
    assert!(Model::parse(&mdl, &mdx[..64]).is_err());
    assert!(Model::parse(&mdl[..mdl.len() - 1], &mdx).is_err());
    // Lenient wrapper mdx_size: omitting the trailing 32-byte 1e7 end-marker row (4 verts * 32 = 128 B
    // while wrapper says 160 B) still parses cleanly because every mesh's vertex rows fit in `mdx`.
    let parsed_short = Model::parse(&mdl, &mdx[..128]).unwrap();
    assert_eq!(parsed_short.nodes[1].mesh().unwrap().vertex_data.positions.len(), 4);

    // The plane's first child slot pointing back at the root makes a cycle.
    let model = Model::parse(&mdl, &mdx).unwrap();
    assert_eq!(model.nodes.len(), 2);
    let data = &mdl[WRAPPER_SIZE..];
    let root = u32::from_le_bytes(data[0x28..0x2c].try_into().unwrap()) as usize;
    let children = u32::from_le_bytes(data[root + 0x2c..root + 0x30].try_into().unwrap()) as usize;
    let plane = u32::from_le_bytes(data[children..children + 4].try_into().unwrap()) as usize;
    let mut cyclic = mdl.clone();
    let at = WRAPPER_SIZE + plane + 0x2c;
    cyclic[at..at + 4].copy_from_slice(&(children as u32).to_le_bytes());
    cyclic[at + 4..at + 8].copy_from_slice(&1u32.to_le_bytes());
    let error = Model::parse(&cyclic, &mdx).unwrap_err().to_string();
    assert!(error.contains("reached twice"), "{error}");

    // An unknown node type.
    mdl[WRAPPER_SIZE + plane] = 0x23;
    let error = Model::parse(&mdl, &mdx).unwrap_err().to_string();
    assert!(error.contains("unknown node type 0x23"), "{error}");
}

#[test]
fn survives_corrupted_words() {
    // Every word of the model data set to garbage: the reader may fail, but must not panic.
    let (mdl, mdx) = sample(Game::Kotor2);
    for at in (WRAPPER_SIZE..mdl.len()).step_by(2) {
        for garbage in [u32::MAX, 0x7fff_fff0, 0x8000] {
            let mut bad = mdl.clone();
            let end = (at + 4).min(bad.len());
            bad[at..end].copy_from_slice(&garbage.to_le_bytes()[..end - at]);
            let _ = Model::parse(&bad, &mdx);
        }
    }
}

#[test]
fn writes_what_it_reads() {
    for game in [Game::Kotor1, Game::Kotor2] {
        let (mdl, mdx) = sample(game);
        let model = Model::parse(&mdl, &mdx).unwrap();
        let (written, written_mdx) = model.write().unwrap();
        let again = Model::parse(&written, &written_mdx).unwrap();
        assert_eq!(again, model);
        // The MDX keeps its layout: the plane's rows where they were, then the end row.
        let rows = &written_mdx[..mdx.len()];
        assert_eq!(rows, mdx.as_slice());
    }
}

#[test]
fn converts_kotor1_models_to_kotor2_layout() {
    let (mdl, mdx) = sample(Game::Kotor1);
    let kotor1 = Model::parse(&mdl, &mdx).unwrap();
    let converted = kotor1.for_game(Game::Kotor2);
    assert_eq!(converted.function_pointers, Game::KOTOR2_MODEL);
    assert_eq!(converted.animations[0].function_pointers, Game::KOTOR2_ANIMATION);
    let mesh = converted.nodes[1].mesh().unwrap();
    assert_eq!(mesh.function_pointers, Game::KOTOR2_TRIMESH);
    assert_eq!((mesh.dirt_enabled, mesh.dirt_texture, mesh.dirt_coordinate_space), (false, 1, 1));
    let (written, written_mdx) = converted.write().unwrap();
    let again = Model::parse(&written, &written_mdx).unwrap();
    assert_eq!(again.game, Game::Kotor2);
    assert_eq!(again, converted);
    // One mesh: KOTOR II's header is 8 bytes longer, the rest is laid out alike.
    assert_eq!(written.len(), kotor1.write().unwrap().0.len() + 8);
    // And back.
    assert_eq!(converted.for_game(Game::Kotor1), kotor1);
}

#[test]
fn packs_quaternions_the_engine_unpacks() {
    // Keys inside the unit sphere; longer ones are normalized, which packing cannot undo (the
    // reader keeps those words for the writer).
    for word in [PACKED_IDENTITY, PACKED_QUARTER_Z, 2046 | 1023 << 11 | 511 << 22, 1000 | 1100 << 11 | 600 << 22] {
        let q = unpack_quaternion(word);
        assert_eq!(unpack_quaternion(pack_quaternion(q)), q, "{word:#x}");
    }
    // A key with negative w is the same rotation negated.
    let q = unpack_quaternion(PACKED_QUARTER_Z);
    assert_eq!(pack_quaternion(q.map(|v| -v)), pack_quaternion(q));
}

#[test]
fn rejects_what_it_cannot_write() {
    let (mdl, mdx) = sample(Game::Kotor2);
    let model = Model::parse(&mdl, &mdx).unwrap();
    let mut bad = model.clone();
    bad.nodes[0].children.push(0);
    assert!(bad.write().unwrap_err().to_string().contains("reached twice"));
    let mut bad = model.clone();
    bad.nodes[1].flags = NODE_HEADER | NODE_LIGHT;
    assert!(bad.write().unwrap_err().to_string().contains("doesn't match its part"));
    let mut bad = model.clone();
    if let Part::Mesh(mesh) = &mut bad.nodes[1].part {
        mesh.vertex_data.normals.pop();
    }
    assert!(bad.write().is_err());
}
