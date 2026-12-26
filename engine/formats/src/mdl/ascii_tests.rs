use super::ascii::{AsciiOptions, parse_ascii_raw, through_x87};
use super::ascii_scan::*;
use super::*;

fn raw(text: &str) -> super::ascii::AsciiParse {
    parse_ascii_raw(text.as_bytes(), AsciiOptions::default()).expect("reads")
}

fn model(nodes: &str) -> String {
    format!("newmodel m\nbeginmodelgeom m\nnode dummy root\n  parent NULL\nendnode\n{nodes}endmodelgeom m\ndonemodel m\n")
}

fn node<'a>(p: &'a super::ascii::AsciiParse, name: &str) -> &'a super::ascii::AsciiNode {
    p.geometry.nodes.iter().find(|n| n.name.eq_ignore_ascii_case(name.as_bytes())).expect("node")
}

/// MSVC sscanf: -1 when the text ends before the first conversion, the count so far when a
/// conversion finds no number.
#[test]
fn sscanf_counts_as_the_crt() {
    assert_eq!(sscanf(b"   \r\n", &[Conv::F]).0, -1);
    assert_eq!(sscanf(b"abc", &[Conv::F]).0, 0);
    assert_eq!(sscanf(b" 1.5 x", &[Conv::F, Conv::F]).0, 1);
    assert_eq!(sscanf(b"-.5e1 +3", &[Conv::F, Conv::D]).1, vec![Value::F(-5.0), Value::D(3)]);
    assert_eq!(sscanf(b"2.", &[Conv::F]).1, vec![Value::F(2.0)]);
    // "%d %c": the character after white space (a list's count followed by data).
    assert_eq!(sscanf(b" 3\r\n", &[Conv::D, Conv::C]).0, 1);
    assert_eq!(sscanf(b" 3 b", &[Conv::D, Conv::C]).0, 2);
}

#[test]
fn field_parsers() {
    let mut v = 7;
    parse_int(b" true", &mut v);
    assert_eq!(v, 1);
    parse_int(b" FALSE", &mut v);
    assert_eq!(v, 0);
    parse_int(b" maybe", &mut v);
    assert_eq!(v, 0);
    parse_int(b" 12.9", &mut v);
    assert_eq!(v, 12);
    let mut b = false;
    parse_bool(b" 1", &mut b);
    assert!(b);
    parse_bool(b" yes", &mut b);
    assert!(b, "an unknown word leaves it");
    parse_bool(b" FALSE", &mut b);
    assert!(!b);
    let mut name = b"old".to_vec();
    parse_name(b"   ", &mut name);
    assert_eq!(name, b"old");
    parse_name(b" new\r\n", &mut name);
    assert_eq!(name, b"new");
    let mut word = 0u16;
    parse_word(b" -1", &mut word);
    assert_eq!(word, 0xffff);
}

/// and Quaternion::Quaternion: a zero axis or a zero angle is the identity
/// (w, x, y, z) = (1, 0, 0, 0); otherwise the unit axis times the sine of half the angle.
#[test]
fn orientations_are_axis_angle() {
    assert_eq!(parse_orientation(b" 0 0 0 1.5"), [1.0, 0.0, 0.0, 0.0]);
    assert_eq!(parse_orientation(b" 0 0 1 0"), [1.0, 0.0, 0.0, 0.0]);
    let q = parse_orientation(b" 0 0 2 3.14159265");
    assert!(q[0].abs() < 1e-6 && (q[3] - 1.0).abs() < 1e-6, "{q:?}");
}

/// Parse_AurGenericKey: five values are a time and an axis-angle, stored (x, y, z, w) after the time.
#[test]
fn five_value_keys_become_quaternions() {
    let mut key = AurKey::default();
    parse_key(b" 0.5 0 0 1 0", &mut key);
    assert_eq!(key.count, 5);
    assert_eq!(&key.v[..5], &[0.5, 0.0, 0.0, 0.0, 1.0]);
    parse_key(b" 0.5 1 2 3", &mut key);
    assert_eq!((key.count, &key.v[..4]), (4, &[0.5, 1.0, 2.0, 3.0][..]));
}

/// AddGenericControllerSingle: one row at time 0, the column byte the value count (1, 3, 4).
#[test]
fn single_controllers() {
    let p = raw(&model("node dummy a\n  parent root\n  position 1 2 3\n  scale 2\n  orientation 0 0 0 0\nendnode\n"));
    let a = node(&p, "a");
    assert_eq!(a.position, [1.0, 2.0, 3.0]);
    let c: Vec<_> = a.controllers.iter().map(|c| (c.kind, c.target, c.rows, c.time_index, c.data_index, c.columns)).collect();
    assert_eq!(c, vec![(8, 0xffff, 1, 0, 1, 3), (36, 0xffff, 1, 4, 5, 1), (20, 0xffff, 1, 6, 7, 4)]);
    let words: Vec<f32> = a.data.iter().map(|&w| f32::from_bits(w)).collect();
    assert_eq!(words, vec![0.0, 1.0, 2.0, 3.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
}

/// AddGenericController / AddBezierController with both list forms: the count
/// form, and the endlist form that grows the list by copying its last key.
#[test]
fn key_lists() {
    let text = model(
        "node dummy a\n  parent root\n  positionkey 2\n    0 1 2 3\n    1 4 5 6\n  scalekey\n    0 1\n    2 3\nendlist\n  positionbezierkey 1\n    0 1 2 3 4 5 6 7 8 9\nendnode\n",
    );
    let p = raw(&text);
    let a = node(&p, "a");
    let c: Vec<_> = a.controllers.iter().map(|c| (c.kind, c.target, c.rows, c.columns)).collect();
    assert_eq!(c, vec![(8, 0x10, 2, 3), (36, 0xffff, 2, 1), (8, 0x10, 1, 0x13)]);
    assert_eq!(a.data.len(), 2 + 6 + 2 + 2 + 1 + 9);
}

/// drops the middle of three equal orientation keys; packs the rest
/// (w < 0 negated first), unless the model's subclassification has bit 2.
#[test]
fn orientation_keys_reduced_and_packed() {
    let keys = "  orientationkey 4\n    0 0 0 1 0\n    1 0 0 1 0\n    2 0 0 1 0\n    3 1 0 0 3.14159265\n";
    let p = raw(&model(&format!("node dummy a\n  parent root\n{keys}endnode\n")));
    let c = &node(&p, "a").controllers[0];
    assert_eq!((c.rows, c.columns), (3, 2));
    let identity = node(&p, "a").data[3];
    assert_eq!(identity, 1023 | 1023 << 11 | 511 << 22);
    let text = format!("newmodel m\nsubclassification 2\nbeginmodelgeom m\nnode dummy root\n  parent NULL\n{keys}endnode\nendmodelgeom m\n");
    let p = raw(&text);
    assert_eq!(p.geometry.nodes[0].controllers[0].columns, 4);
}

#[test]
fn packed_words_go_through_the_fpu() {
    assert_eq!(through_x87(0xff9f_fbff), 0xffdf_fbff);
    assert_eq!(through_x87(0x7f80_0000), 0x7f80_0000, "infinity stays");
    assert_eq!(through_x87(0x3f80_0000), 0x3f80_0000);
}

/// ParseNode: the type word picks the node (anything else is a dummy); names go into the table
/// in reading order and nodes are numbered; a node without a parent that isn't the root fails.
#[test]
fn parse_node_types_names_and_numbers() {
    let p = raw(&model("node trimesh m1\n  parent root\nendnode\nnode thing x\n  parent m1\nendnode\n"));
    assert_eq!(p.geometry.nodes.iter().map(|n| (n.flags, n.supernode, n.name_index)).collect::<Vec<_>>(), vec![(1, 0, 0), (0x21, 1, 1), (1, 2, 2)]);
    assert_eq!(p.names, vec![b"root".to_vec(), b"m1".to_vec(), b"x".to_vec()]);
    assert!(parse_ascii_raw(model("node dummy y\nendnode\n").as_bytes(), AsciiOptions::default()).is_err());
}

/// In an animation the node becomes a dummy holding the controllers, its name found in the
/// model's table from the end (or added), its header position the constructor's.
#[test]
fn animation_nodes_become_dummies() {
    let text = format!(
        "{}newanim run m\n  length 2\n  event 1 b\n  event 0.5 a\n  event 1 c\nnode light root\n  parent NULL\n  position 1 1 1\n  radiuskey 1\n    0 3\nendnode\nnode dummy extra\n  parent root\nendnode\ndoneanim run m\n",
        model("").replace("donemodel m\n", "")
    );
    let p = raw(&text);
    let a = &p.animations[0];
    let root = &a.geometry.nodes[0];
    assert_eq!((root.flags, root.name_index, root.position), (1, 0, [0.0; 3]));
    assert_eq!(root.controllers.iter().map(|c| c.kind).collect::<Vec<_>>(), vec![8, 88]);
    assert_eq!(a.geometry.nodes[1].name_index, 1);
    assert_eq!(p.names.len(), 2);
    let events: Vec<_> = a.events.iter().map(|(t, n)| (*t, n.clone())).collect();
    assert_eq!(events, vec![(0.5, b"a".to_vec()), (1.0, b"c".to_vec()), (1.0, b"b".to_vec())]);
}

/// MdlNodeEmitter::InternalParseField: the flag words set bits only; random 3 sets two; p2p_sel
/// only as 1. : the model's radius rises to 40.
#[test]
fn emitter_flags_and_radius() {
    let p = raw(&model("node emitter e\n  parent root\n  random 3\n  p2p_sel 2\n  bounce 1\n  bounce 0\n  render Normal\nendnode\n"));
    let e = &node(&p, "e").emitter;
    assert_eq!(e.flags, 0x20 | 0x1000 | 0x10);
    assert_eq!(e.render, b"Normal");
    assert_eq!(p.radius, 40.0);
}

/// : with seven values the split is the axis the children's boxes lie apart along.
#[test]
fn aabb_split_from_children() {
    let text = model("node aabb w\n  parent root\n  aabb 0 0 0 2 2 2 -1\n    0 0 0 1 1 1 0\n    0 0 0 1 1 3 1\nendnode\n");
    let p = raw(&text);
    let tree = node(&p, "w").mesh.as_ref().unwrap().aabb.as_ref().unwrap();
    assert_eq!(tree.split, 4, "z: the second child's box reaches further up");
    assert_eq!(tree.children[1].as_ref().unwrap().face, 1);
}

const QUAD: &str = "  verts 5\n    0 0 0\n    1 0 0\n    1 1 0\n    0 1 0\n    9 9 9\n  tverts 1\n    0 0 0\n  faces 3\n    0 1 2 1 0 0 0 3\n    0 2 3 1 0 0 0 4\n    0 0 1 1 0 0 0 5\n";

#[test]
fn trimesh_finishing() {
    let p = raw(&model(&format!("node trimesh q\n  parent root\n  texture1 abcdefghijklmnopqrstuvwxyz\n{QUAD}endnode\n")));
    let m = node(&p, "q").mesh.as_ref().unwrap();
    let b = m.built.as_ref().unwrap();
    assert_eq!(m.texture0, b"NULL");
    assert_eq!(m.texture1.len(), 16);
    assert_eq!(b.positions.len(), 4);
    assert_eq!(b.faces.len(), 2);
    assert_eq!(b.faces.iter().map(|f| f.material).collect::<Vec<_>>(), vec![3, 4]);
    // Face 0's third edge (2, 0) is face 1's first: matches a corner and either other corner.
    assert_eq!(b.faces[0].adjacent, [0xffff, 0xffff, 1]);
    assert_eq!(b.faces[1].adjacent, [0, 0xffff, 0xffff]);
    assert_eq!(b.faces[0].normal, [0.0, 0.0, 1.0]);
    assert_eq!(b.normals[0], [0.0, 0.0, 1.0]);
    assert_eq!(m.bmax, [9.0, 9.0, 9.0]);
    assert_eq!(m.bmin, [0.0, 0.0, 0.0]);
    assert_eq!(b.index_lists, vec![vec![0, 1, 2, 0, 2, 3]]);
    assert_eq!((b.layout.stride, b.layout.flags, b.texture_count), (32, 0x23, 1));
    assert_eq!(b.total_area, 1.0);
    assert_eq!(p.mdx_used, 5 * 32);
}

/// The MDX rows of the next mesh start at the extent plus the extent's remainder by 16 (not
/// rounded up to 16).
#[test]
fn mdx_offsets_add_the_remainder() {
    let tri = "  verts 3\n    0 0 0\n    1 0 0\n    0 1 0\n  faces 1\n    0 1 2 1 0 0 0 0\n";
    let p = raw(&model(&format!("node trimesh a\n  parent root\n{tri}endnode\nnode trimesh b\n  parent root\n{tri}endnode\n")));
    // a: 4 rows of 24 bytes = 96 (remainder 0); b at 96.
    assert_eq!(node(&p, "b").mesh.as_ref().unwrap().built.as_ref().unwrap().mdx_offset, 96);
    let p = raw(&model(&format!("node trimesh a\n  parent root\n{tri}endnode\nnode trimesh b\n  parent root\n{tri}endnode\nnode trimesh c\n  parent root\n{tri}endnode\n")));
    assert_eq!(node(&p, "c").mesh.as_ref().unwrap().built.as_ref().unwrap().mdx_offset, 192);
    let one = "  verts 3\n    0 0 0\n    1 0 0\n    0 1 0\n  tverts 3\n    0 0 0\n    1 0 0\n    0 1 0\n  faces 1\n    0 1 2 1 0 1 2 0\n";
    let p = raw(&model(&format!("node trimesh a\n  parent root\n{one}endnode\nnode trimesh b\n  parent root\n{tri}endnode\n")));
    // a: 4 rows of 32 = 128; then b at 128 + 0. Then b's 96 bytes leave 224, remainder 0.
    assert_eq!(p.mdx_used, 224);
}

/// Smoothing groups: faces sharing a position and a group bit share its normal
/// a face of group 0 smooths with nothing.
#[test]
fn smoothing_groups_share_normals() {
    let fold = "  verts 4\n    0 0 0\n    1 0 0\n    0 1 0\n    0 0 1\n  faces 2\n    0 1 2 GA 0 0 0 0\n    0 3 1 GB 0 0 0 0\n";
    let flat = raw(&model(&format!("node trimesh f\n  parent root\n{}endnode\n", fold.replace("GA", "1").replace("GB", "2"))));
    assert_eq!(flat.geometry.nodes[1].mesh.as_ref().unwrap().built.as_ref().unwrap().positions.len(), 6);
    let smooth = raw(&model(&format!("node trimesh s\n  parent root\n{}endnode\n", fold.replace("GA", "1").replace("GB", "1"))));
    assert_eq!(smooth.geometry.nodes[1].mesh.as_ref().unwrap().built.as_ref().unwrap().positions.len(), 4);
    let zero = raw(&model(&format!("node trimesh z\n  parent root\n{}endnode\n", fold.replace("GA", "0").replace("GB", "0"))));
    assert_eq!(zero.geometry.nodes[1].mesh.as_ref().unwrap().built.as_ref().unwrap().positions.len(), 6);
}

/// The dangly build keeps each vertex's constraint and adds no area.
#[test]
fn dangly_constraints_follow_the_vertices() {
    let text = model("node danglymesh d\n  parent root\n  verts 3\n    0 0 0\n    1 0 0\n    0 1 0\n  constraints 3\n    5\n    6\n    7\n  faces 1\n    2 1 0 1 0 0 0 0\n  period 2\nendnode\n");
    let p = raw(&text);
    let m = node(&p, "d").mesh.as_ref().unwrap();
    let b = m.built.as_ref().unwrap();
    assert_eq!(b.constraints.as_deref(), Some(&[7.0, 6.0, 5.0][..]));
    assert_eq!((b.total_area, m.period), (0.0, 2.0));
}

/// Model::load picks the reader by the first byte, as Input::Read does; a model written as text
/// reads back to the same tree, controllers and settings.
#[test]
fn round_trip_of_the_sample() {
    let (mdl, mdx) = super::tests::sample_for_ascii();
    let binary = Model::load(&mdl, &mdx).unwrap();
    let text = write_ascii(&binary);
    let back = Model::load(text.as_bytes(), &[]).unwrap();
    let rt = compare_round_trip(&binary, &back);
    for name in ["model nodes: tree (names, parents, children)", "controllers: values exact", "meshes: settings (textures, colours, flags)", "faces: materials"] {
        if let Some(t) = rt.categories.get(name) {
            assert_eq!(t.different, 0, "{name}: {:?}", t.example);
        }
    }
    assert_eq!(back.nodes.len(), binary.nodes.len());
}

/// A lightsaber's text: side B's eight corners first (vertices 0..8, in the xy-plane, marked by
/// the colours' blue part), then side A's (8..16, in the xz-plane, red part); side A's faces first.
fn saber_text(drop_mark: Option<usize>) -> String {
    let mut t = String::from("node lightsaber blade\n  parent root\n  verts 16\n");
    for c in 0..8 {
        t += &format!("    {} {} 0\n", c % 4, c / 4);
    }
    for c in 0..8 {
        t += &format!("    {} 0 {}\n", c % 4, c / 4);
    }
    t += "  tverts 16\n";
    for v in 0..16 {
        t += &format!("    {} 0.5 0\n", v as f32 / 16.0);
    }
    t += "  colors 16\n";
    for side in 0..2 {
        for c in 0..8 {
            let mark = if drop_mark == Some(c) { 1.0 } else { c as f32 / 255.0 };
            t += &if side == 0 { format!("    1 1 {mark}\n") } else { format!("    {mark} 1 1\n") };
        }
    }
    t += "  faces 12\n";
    for (base, group) in [(8, 1), (0, 2)] {
        for q in 0..3 {
            for [x, y, z] in [[base + q, base + q + 1, base + q + 5], [base + q, base + q + 5, base + q + 4]] {
                t += &format!("    {x} {y} {z} {group} {x} {y} {z} 7\n");
            }
        }
    }
    t + "endnode\n"
}

/// : the blade's 176 vertices from the corners the colours mark (red part: the first
/// side, blue part: the second), each side's first four corners then twenty times; vertex j's
/// normal is the j-th smoothed corner's (here side A's corners take side B's normals and the other
/// way round, as the game's do); MDX stride 0, texture count 1, no index list, no area.
#[test]
fn lightsaber_blade_from_marked_corners() {
    let p = raw(&model(&saber_text(None)));
    let m = node(&p, "blade").mesh.as_ref().unwrap();
    let b = m.built.as_ref().unwrap();
    assert_eq!(b.positions.len(), super::ascii_finish::SABER_VERTICES);
    assert_eq!(b.positions.len(), 176);
    let a_corner = |c: usize| [(c % 4) as f32, 0.0, (c / 4) as f32];
    let b_corner = |c: usize| [(c % 4) as f32, (c / 4) as f32, 0.0];
    for c in 0..8 {
        assert_eq!(b.positions[c], a_corner(c), "side A corner {c}");
        assert_eq!(b.positions[88 + c], b_corner(c), "side B corner {c}");
        assert_eq!(b.uvs[0][c], [(8 + c) as f32 / 16.0, 0.5]);
        assert_eq!(b.uvs[0][88 + c], [c as f32 / 16.0, 0.5]);
    }
    for k in 0..20 {
        for s in 0..4 {
            assert_eq!(b.positions[8 + 4 * k + s], a_corner(s));
            assert_eq!(b.positions[96 + 4 * k + s], b_corner(s));
            assert_eq!(b.uvs[0][96 + 4 * k + s], b.uvs[0][88 + s]);
        }
    }
    // Side A's faces come first, so the normal list starts with its eight corners (normals along y);
    // side A's marked vertices are 8..16, whose entries are side B's corners (normals along z).
    assert!(b.normals[0][2].abs() > 0.99, "{:?}", b.normals[0]);
    assert!(b.normals[88][1].abs() > 0.99, "{:?}", b.normals[88]);
    assert_eq!((b.layout.stride, b.texture_count, b.total_area, b.mdx_offset), (0, 1, 0.0, 0));
    assert!(b.index_lists.is_empty());
    assert_eq!(b.faces.len(), 12);
    assert!(b.faces.iter().all(|f| f.material == 7));
    assert_eq!(p.mdx_used, 0, "no MDX rows");
    let back = parse_ascii(model(&saber_text(None)).as_bytes(), AsciiOptions::default()).unwrap();
    let Part::Mesh(mesh) = &back.nodes[1].part else { panic!("mesh") };
    let MeshKind::Lightsaber(saber) = &mesh.kind else { panic!("lightsaber") };
    assert_eq!((saber.positions.len(), saber.uvs.len(), saber.normals.len(), mesh.vertices.len()), (176, 176, 176, 176));
    assert!(mesh.vertex_data.positions.is_empty(), "the binary reader keeps a blade's vertices in its part");
}

/// The marks: `ftol(part * 255 + 0.5)` in doubles; a corner no vertex marks is an error here (the
/// exe reads on past the colour list).
#[test]
fn lightsaber_marks() {
    use super::ascii_finish::saber_mark;
    for k in 0..8 {
        assert_eq!(saber_mark(k as f32 / 255.0), k);
    }
    assert_eq!(saber_mark(1.0), 255);
    assert_eq!(saber_mark(f32::NAN), i32::MIN);
    assert!(parse_ascii_raw(model(&saber_text(Some(3))).as_bytes(), AsciiOptions::default()).is_err());
}

#[test]
fn vertex_index_lists_take_their_counts() {
    let tri = "  verts 3\n    0 0 0\n    1 0 0\n    0 1 0\n  faces 1\n    0 1 2 1 0 0 0 0\n";
    let lists = "  vertexindicescount 2\n    2\n    1\n  vertexindices 2\n    3\n      7\n      65544\n      9\n    1\n      4\n  leftoverfaces 2\n    5\n    6\n";
    let p = raw(&model(&format!("node trimesh t\n  parent root\n{tri}{lists}endnode\n")));
    let m = node(&p, "t").mesh.as_ref().unwrap();
    assert_eq!(m.index_lists, vec![vec![7, 65544, 9], vec![4]]);
    assert_eq!((m.index_counts.clone(), m.leftover_faces.clone()), (vec![2, 1], vec![5, 6]));
    assert_eq!(m.built.as_ref().unwrap().index_lists, vec![vec![7, 8], vec![4], vec![0, 1, 2]]);
    let short = "  vertexindices 1\n    1\n      4\n";
    assert!(parse_ascii_raw(model(&format!("node trimesh t\n  parent root\n{tri}{short}endnode\n")).as_bytes(), AsciiOptions::default()).is_err());
}

/// Parse_SkinVertexWeight sets every name and the last three weights but not the first weight:
/// in the endlist form a line
/// without bones keeps the previous vertex's first weight; in the counted form it is the fresh
/// element's (the heap's in the game, 0 here).
#[test]
fn weights_keep_the_first_weight_of_the_element() {
    let skin = |list: &str| {
        let text = model(&format!(
            "node dummy b\n  parent root\nendnode\nnode skin s\n  parent root\n  verts 2\n    0 0 0\n    1 0 0\n{list}endnode\n"
        ));
        let p = raw(&text);
        node(&p, "s").mesh.as_ref().unwrap().weights.iter().map(|w| (w.weights, w.count)).collect::<Vec<_>>()
    };
    assert_eq!(skin("  weights\n    b 0.75\n\nendlist\n"), vec![([0.75, 0.0, 0.0, 0.0], 1), ([0.75, 0.0, 0.0, 0.0], 0)]);
    assert_eq!(skin("  weights 2\n    b 0.75\n\n"), vec![([0.75, 0.0, 0.0, 0.0], 1), ([0.0, 0.0, 0.0, 0.0], 0)]);
}

/// : the engine appends the last face's
/// record (five words, three of them array pointers) and its by-value copy's destructor frees those
/// arrays, which both faces then point at; the next line's arrays are allocated afresh and (the
/// allocator handing back the blocks just freed) are those same blocks, so every face of the form
/// but the last reads the last line's corners and the arrays are freed twice. Modelled here with a
/// last-freed-first-reused heap; the Rust's faces each keep their own line (`face_list_add`'s deep copy).
#[test]
fn the_endlist_face_form_shares_freed_arrays_in_the_game() {
    // the game's memory: arrays by block number, a free list reused last-in first-out.
    struct Heap {
        blocks: Vec<[i32; 3]>,
        free: Vec<usize>,
        frees: Vec<usize>,
    }
    impl Heap {
        fn alloc(&mut self) -> usize {
            self.free.pop().unwrap_or_else(|| {
                self.blocks.push([0; 3]);
                self.blocks.len() - 1
            })
        }
        fn release(&mut self, b: usize) {
            self.frees.push(b);
            self.free.push(b);
        }
    }
    let lines = [[0, 1, 2], [3, 4, 5], [6, 7, 8]];
    let mut heap = Heap { blocks: Vec::new(), free: Vec::new(), frees: Vec::new() };
    // the game's list: each face its position array's block.
    let mut faces: Vec<usize> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if faces.is_empty() {
            faces.push(usize::MAX);
        } else if faces.len() == i {
            // : the copy goes in, then the by-value record's destructor frees its array.
            let last = faces[i - 1];
            faces.push(last);
            heap.release(last);
        }
        // : the line's array allocated afresh.
        let b = heap.alloc();
        heap.blocks[b] = *line;
        faces[i] = b;
    }
    let exe: Vec<[i32; 3]> = faces.iter().map(|&b| heap.blocks[b]).collect();
    assert_eq!(exe, [[6, 7, 8]; 3], "every face of the form reads the last line's corners");
    assert_eq!(heap.frees, [0, 0], "and the one block is freed while two faces hold it");
    // The Rust: each face its own line.
    let text = model("node trimesh m\n  parent root\n  verts 9\n    0 0 0\n    1 0 0\n    0 1 0\n    1 1 0\n    2 0 0\n    0 2 0\n    2 2 0\n    3 0 0\n    0 3 0\n  faces\n    0 1 2 1 0 0 0 0\n    3 4 5 1 0 0 0 0\n    6 7 8 1 0 0 0 0\n  endlist\nendnode\n");
    let p = raw(&text);
    let m = node(&p, "m");
    let mesh = m.mesh.as_ref().expect("a mesh");
    assert_eq!(mesh.faces.iter().map(|f| f.v).collect::<Vec<_>>(), lines.to_vec());
    let mut list = Vec::new();
    face_list_add(&mut list, mesh.faces[0]);
    assert_eq!(list, [mesh.faces[0]]);
}

#[test]
fn huge_list_count_on_tiny_input_does_not_oom() {
    // A 1-line "weights 16777216" with only two trailing lines must not allocate ~2 GiB.
    let text = model("node skin s\n  parent root\n  weights 16777216\n");
    let p = raw(&text);
    assert_eq!(node(&p, "s").mesh.as_ref().unwrap().weights.len(), 2);

    // Truncated immediately after the count: 0 entries pushed, no allocation blowup.
    let eof = "newmodel m\nbeginmodelgeom m\nnode dummy root\n  parent NULL\nendnode\nnode skin s\n  parent root\n  weights 16777216\n";
    let p_eof = raw(eof);
    assert!(node(&p_eof, "s").mesh.as_ref().unwrap().weights.is_empty());
}
