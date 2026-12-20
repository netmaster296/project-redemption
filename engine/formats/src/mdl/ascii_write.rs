//! Writing a model as text the ASCII reader takes back (ours, not the game's: the engine has no ASCII
//! writer). The round trip of section 4 runs every model of the install through it
//! and [`super::parse_ascii`]; `tsl mdl ascii write NAME OUT` writes one.
//!
//! What the text can't carry, the reader rebuilds the game's way: the vertices from the faces'
//! corners, the normals from smoothing groups, the planes, adjacency, bounds and area. The
//! smoothing groups are chosen from the binary vertex normals: faces whose corners at a position
//! share a normal go into one group, and groups that meet at a position with different normals
//! get different bits (32 at most, so crowded vertices can merge groups).
//!
//! A lightsaber is written as the text its finishing expects: its sixteen marked
//! corners (vertices 0..8 and 88..96 of the binary blade) as `verts` and `tverts`, `colors` whose
//! red part marks the first side's corners and blue part the second's (k / 255 for corner k, 1
//! elsewhere), and each side's three quads as faces (group 1, then 2) with the binary faces'
//! materials. The binary faces' own corners are not in the file (their vertex indices point into
//! the corner build's records, which the blade arrays replaced), so the faces are the blade's.

#![allow(clippy::needless_range_loop)]

use std::collections::HashMap;
use std::fmt::Write;

use super::*;

/// `f32` as the shortest text that reads back to the same float.
fn f(v: f32) -> String {
    if v.is_finite() { format!("{v}") } else { "0".into() }
}

fn v3(v: [f32; 3]) -> String {
    format!("{} {} {}", f(v[0]), f(v[1]), f(v[2]))
}

/// A rotation (x, y, z, w) as the `x y z angle` the reader turns back into it.
fn axis_angle(q: [f32; 4]) -> String {
    let [x, y, z, qw] = q.map(f64::from);
    let s = (1.0 - (qw * qw).min(1.0)).sqrt();
    if s < 1e-12 || (x == 0.0 && y == 0.0 && z == 0.0) {
        return "0 0 0 0".into();
    }
    let angle = 2.0 * qw.clamp(-1.0, 1.0).acos();
    let len = (x * x + y * y + z * z).sqrt();
    format!("{} {} {} {}", f((x / len) as f32), f((y / len) as f32), f((z / len) as f32), f(angle as f32))
}

/// The ASCII name of a controller kind on a node of type `flags`.
fn controller_word(flags: u16, kind: u32) -> Option<&'static str> {
    match kind {
        8 => return Some("position"),
        20 => return Some("orientation"),
        36 => return Some("scale"),
        _ => {}
    }
    let table: &[(&'static str, u32)] = if flags & NODE_LIGHT != 0 {
        &ascii::LIGHT_CONTROLLERS
    } else if flags & NODE_EMITTER != 0 {
        &ascii::EMITTER_CONTROLLERS
    } else if flags & NODE_MESH != 0 {
        &ascii::MESH_CONTROLLERS
    } else {
        &[]
    };
    table.iter().find(|(_, k)| *k == kind).map(|(n, _)| *n)
}

fn controller(out: &mut String, flags: u16, c: &Controller) {
    let Some(word) = controller_word(flags, c.kind) else { return };
    let orientation = c.kind == Controller::ORIENTATION && !c.is_bezier();
    let value = |i: usize| -> String {
        let key = c.key(i);
        if orientation && key.len() == 4 {
            axis_angle([key[0], key[1], key[2], key[3]])
        } else {
            key.iter().map(|&v| f(v)).collect::<Vec<_>>().join(" ")
        }
    };
    if c.keys() == 1 && c.times[0] == 0.0 && !c.is_bezier() && c.target == 0xffff {
        let _ = writeln!(out, "  {word} {}", value(0));
        return;
    }
    let suffix = if c.is_bezier() { "bezierkey" } else { "key" };
    let _ = writeln!(out, "  {word}{suffix} {}", c.keys());
    for i in 0..c.keys() {
        let _ = writeln!(out, "    {} {}", f(c.times[i]), value(i));
    }
}

/// Smoothing groups for the faces (see the module comment), one bit each.
fn smoothing_groups(mesh: &Mesh, position_ids: &[usize]) -> Vec<u32> {
    let faces = &mesh.faces;
    let normal = |v: u16| mesh.vertex_data.normals.get(v as usize).map(|n| n.map(f32::to_bits));
    let mut parent: Vec<usize> = (0..faces.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    type Corners = Vec<(usize, Option<[u32; 3]>)>;
    let mut at_position: HashMap<usize, Corners> = HashMap::new();
    for (i, face) in faces.iter().enumerate() {
        for &v in &face.vertices {
            let Some(&p) = position_ids.get(v as usize) else { continue };
            at_position.entry(p).or_default().push((i, normal(v)));
        }
    }
    for corners in at_position.values() {
        for a in 0..corners.len() {
            for b in a + 1..corners.len() {
                if corners[a].1 == corners[b].1 {
                    let (x, y) = (root(&mut parent, corners[a].0), root(&mut parent, corners[b].0));
                    parent[x] = y;
                }
            }
        }
    }
    let component: Vec<usize> = (0..faces.len()).map(|i| root(&mut parent, i)).collect();
    let mut conflicts: HashMap<usize, Vec<usize>> = HashMap::new();
    for corners in at_position.values() {
        for a in 0..corners.len() {
            for b in a + 1..corners.len() {
                let (x, y) = (component[corners[a].0], component[corners[b].0]);
                if x != y {
                    conflicts.entry(x).or_default().push(y);
                    conflicts.entry(y).or_default().push(x);
                }
            }
        }
    }
    let mut colour: HashMap<usize, u32> = HashMap::new();
    let mut groups = Vec::with_capacity(faces.len());
    for &c in &component {
        let bit = match colour.get(&c) {
            Some(&b) => b,
            None => {
                let taken: u32 = conflicts.get(&c).map_or(0, |n| n.iter().filter_map(|o| colour.get(o)).fold(0, |m, b| m | b));
                let b = (0..32).map(|i| 1u32 << i).find(|b| taken & b == 0).unwrap_or(1);
                colour.insert(c, b);
                b
            }
        };
        groups.push(bit);
    }
    groups
}

fn mesh_text(out: &mut String, node: &Node, mesh: &Mesh, names: &[String]) {
    let b = |v: bool| u8::from(v);
    let _ = writeln!(out, "  diffuse {}", v3(mesh.diffuse));
    let _ = writeln!(out, "  ambient {}", v3(mesh.ambient));
    let _ = writeln!(out, "  transparencyhint {}", mesh.transparency_hint as i32);
    for (word, value) in [
        ("shadow", mesh.shadow),
        ("beaming", mesh.beaming),
        ("render", mesh.render),
        ("rotatetexture", mesh.rotate_texture),
        ("lightmapped", mesh.lightmapped),
        ("m_bIsBackgroundGeometry", mesh.background_geometry),
        ("dirt_enabled", mesh.dirt_enabled),
        ("hologram_donotdraw", mesh.hide_in_holograms),
    ] {
        let _ = writeln!(out, "  {word} {}", b(value));
    }
    let _ = writeln!(out, "  dirt_texture {}", mesh.dirt_texture as i16);
    let _ = writeln!(out, "  dirt_worldspace {}", mesh.dirt_coordinate_space as i16);
    for (word, texture) in ["texture0", "texture1"].iter().zip(&mesh.textures) {
        if !texture.is_empty() && !texture.contains(char::is_whitespace) {
            let _ = writeln!(out, "  {word} {texture}");
        }
    }
    if mesh.animate_uv {
        let _ = writeln!(out, "  animateuv 1");
        let _ = writeln!(out, "  uvdirectionx {}", f(mesh.uv_direction[0]));
        let _ = writeln!(out, "  uvdirectiony {}", f(mesh.uv_direction[1]));
        let _ = writeln!(out, "  uvjitter {}", f(mesh.uv_jitter));
        let _ = writeln!(out, "  uvjitterspeed {}", f(mesh.uv_jitter_speed));
    }
    let _ = writeln!(out, "  bmin {}", v3(mesh.bounding_box[0]));
    let _ = writeln!(out, "  bmax {}", v3(mesh.bounding_box[1]));
    if let MeshKind::Lightsaber(saber) = &mesh.kind {
        saber_text(out, mesh, saber);
        return;
    }
    // Positions, each written once.
    let mut ids: HashMap<[u32; 3], usize> = HashMap::new();
    let mut positions: Vec<Vec3> = Vec::new();
    let mut first_vertex: Vec<usize> = Vec::new();
    let position_ids: Vec<usize> = mesh
        .vertices
        .iter()
        .enumerate()
        .map(|(i, p)| {
            *ids.entry(p.map(f32::to_bits)).or_insert_with(|| {
                positions.push(*p);
                first_vertex.push(i);
                positions.len() - 1
            })
        })
        .collect();
    let _ = writeln!(out, "  verts {}", positions.len());
    for p in &positions {
        let _ = writeln!(out, "    {}", v3(*p));
    }
    let uvs = &mesh.vertex_data.uvs;
    let has = |set: usize| uvs[set].len() == mesh.vertices.len() && !mesh.vertices.is_empty();
    if has(0) {
        let _ = writeln!(out, "  tverts {}", uvs[0].len());
        for uv in &uvs[0] {
            let _ = writeln!(out, "    {} {} 0", f(uv[0]), f(uv[1]));
        }
    }
    for set in 1..4 {
        if !has(set) {
            continue;
        }
        let _ = writeln!(out, "  tverts{set} {}", uvs[set].len());
        for uv in &uvs[set] {
            let _ = writeln!(out, "    {} {} 0", f(uv[0]), f(uv[1]));
        }
        if !(set == 1 && mesh.lightmapped && has(0)) {
            let _ = writeln!(out, "  texindices{set} {}", mesh.faces.len());
            for face in &mesh.faces {
                let [a, b, c] = face.vertices;
                let _ = writeln!(out, "    {a} {b} {c}");
            }
        }
    }
    let groups = smoothing_groups(mesh, &position_ids);
    let _ = writeln!(out, "  faces {}", mesh.faces.len());
    for (face, group) in mesh.faces.iter().zip(&groups) {
        let p = face.vertices.map(|v| position_ids.get(v as usize).copied().unwrap_or(0));
        let t = face.vertices;
        let _ = writeln!(out, "    {} {} {} {group} {} {} {} {}", p[0], p[1], p[2], t[0], t[1], t[2], face.material as i32);
    }
    match &mesh.kind {
        MeshKind::Dangly(d) => {
            let _ = writeln!(out, "  displacement {}", f(d.displacement));
            let _ = writeln!(out, "  tightness {}", f(d.tightness));
            let _ = writeln!(out, "  period {}", f(d.period));
            let _ = writeln!(out, "  constraints {}", positions.len());
            for &v in &first_vertex {
                let _ = writeln!(out, "    {}", f(d.constraints.get(v).copied().unwrap_or(0.0)));
            }
        }
        MeshKind::Skin(s) => {
            let _ = writeln!(out, "  weights {}", positions.len());
            for &v in &first_vertex {
                let weights = mesh.vertex_data.bone_weights.get(v).copied().unwrap_or([0.0; 4]);
                let slots = mesh.vertex_data.bone_indices.get(v).copied().unwrap_or([-1.0; 4]);
                let mut line = String::new();
                for (w, slot) in weights.iter().zip(slots) {
                    let Some(name) = (slot >= 0.0)
                        .then(|| s.bones.get(slot as usize))
                        .flatten()
                        .and_then(|&n| names.get(n as usize))
                    else {
                        continue;
                    };
                    let _ = write!(line, " {name} {}", f(*w));
                }
                let _ = writeln!(out, "   {line}");
            }
            let _ = writeln!(out, "  qbone_ref_inv {}", s.qbones.len());
            for q in &s.qbones {
                let _ = writeln!(out, "    {}", axis_angle([q[1], q[2], q[3], q[0]]));
            }
            let _ = writeln!(out, "  tbone_ref_inv {}", s.tbones.len());
            for t in &s.tbones {
                let _ = writeln!(out, "    {}", v3(*t));
            }
            let _ = writeln!(out, "  boneconstantindices {}", s.bone_constants.len());
            for c in &s.bone_constants {
                let _ = writeln!(out, "    {}", *c as i32);
            }
        }
        MeshKind::AnimMesh(a) => {
            let _ = writeln!(out, "  sampleperiod {}", f(a.sample_period));
            let _ = writeln!(out, "  animverts {}", a.vertex_sets.len());
            for v in &a.vertex_sets {
                let _ = writeln!(out, "    {}", v3(*v));
            }
            let _ = writeln!(out, "  animtverts {}", a.uv_sets.len());
            for v in &a.uv_sets {
                let _ = writeln!(out, "    {}", v3(*v));
            }
        }
        MeshKind::Aabb(tree) if !tree.is_empty() => {
            fn walk(out: &mut String, tree: &[AabbNode], i: usize, first: bool, depth: usize) {
                let Some(n) = tree.get(i) else { return };
                let lead = if first { "  aabb " } else { "    " };
                let _ = writeln!(out, "{lead}{} {} {} {}", v3(n.min), v3(n.max), n.face, n.split_axis);
                if n.face == -1 && depth < 64 {
                    for c in n.children {
                        walk(out, tree, c.unwrap_or(usize::MAX), false, depth + 1);
                    }
                }
            }
            walk(out, tree, 0, true, 0);
        }
        _ => {}
    }
    let _ = node;
}

/// A lightsaber's geometry (see the module comment).
fn saber_text(out: &mut String, mesh: &Mesh, saber: &Lightsaber) {
    // The first marked corner of each side in the blade's arrays.
    const SIDES: [usize; 2] = [0, 88];
    let corners: Vec<usize> = SIDES.iter().flat_map(|&s| s..s + 8).collect();
    if corners.iter().any(|&i| i >= saber.positions.len() || i >= saber.uvs.len()) {
        return;
    }
    let _ = writeln!(out, "  verts {}", corners.len());
    for &i in &corners {
        let _ = writeln!(out, "    {}", v3(saber.positions[i]));
    }
    let _ = writeln!(out, "  tverts {}", corners.len());
    for &i in &corners {
        let _ = writeln!(out, "    {} {} 0", f(saber.uvs[i][0]), f(saber.uvs[i][1]));
    }
    let _ = writeln!(out, "  colors {}", corners.len());
    for side in 0..2 {
        for k in 0..8 {
            let mark = f(k as f32 / 255.0);
            let _ = if side == 0 { writeln!(out, "    {mark} 1 1") } else { writeln!(out, "    1 1 {mark}") };
        }
    }
    let _ = writeln!(out, "  faces 12");
    let material = |i: usize| mesh.faces.get(i).map_or(0, |f| f.material as i32);
    for side in 0..2 {
        let b = 8 * side;
        for q in 0..3 {
            for (t, [x, y, z]) in [[b + q, b + q + 1, b + q + 5], [b + q, b + q + 5, b + q + 4]].into_iter().enumerate() {
                let m = material(6 * side + 2 * q + t);
                let _ = writeln!(out, "    {x} {y} {z} {} {x} {y} {z} {m}", side + 1);
            }
        }
    }
}

fn node_text(out: &mut String, model: &Model, nodes: &[Node], index: usize, animation: bool) {
    let node = &nodes[index];
    // An animation node is written as its model node's type, whose parser knows its controllers
    let flags = if animation { model.find(&node.name).map_or(node.flags, |m| model.nodes[m].flags) } else { node.flags };
    let type_name = node_type_name(flags).unwrap_or("dummy");
    let _ = writeln!(out, "node {type_name} {}", node.name);
    let parent = node.parent.map_or("NULL".to_string(), |p| nodes[p].name.clone());
    let _ = writeln!(out, "  parent {parent}");
    for c in &node.controllers {
        controller(out, flags, c);
    }
    if !animation {
        match &node.part {
            Part::Light(l) => {
                let _ = writeln!(out, "  flareradius {}", f(l.flare_radius));
                for (word, v) in [
                    ("lightpriority", l.priority),
                    ("ambientonly", l.ambient_only),
                    ("nDynamicType", l.dynamic_type),
                    ("affectdynamic", l.affect_dynamic),
                    ("shadow", l.shadow),
                    ("generateflare", l.generate_flare),
                    ("fadingLight", l.fading),
                ] {
                    let _ = writeln!(out, "  {word} {}", v as i32);
                }
                let _ = writeln!(out, "  texturenames {}", l.flare_textures.len());
                for t in &l.flare_textures {
                    let _ = writeln!(out, "    {t}");
                }
                for (word, list) in [("flaresizes", &l.flare_sizes), ("flarepositions", &l.flare_positions)] {
                    let _ = writeln!(out, "  {word} {}", list.len());
                    for v in list {
                        let _ = writeln!(out, "    {}", f(*v));
                    }
                }
                let _ = writeln!(out, "  flarecolorshifts {}", l.flare_color_shifts.len());
                for v in &l.flare_color_shifts {
                    let _ = writeln!(out, "    {}", v3(*v));
                }
            }
            Part::Emitter(e) => {
                for (word, v) in [("deadspace", e.dead_space), ("blastRadius", e.blast_radius), ("blastLength", e.blast_length)] {
                    let _ = writeln!(out, "  {word} {}", f(v));
                }
                for (word, v) in [
                    ("numBranches", e.branch_count),
                    ("controlptsmoothing", e.control_point_smoothing),
                    ("xgrid", e.x_grid),
                    ("ygrid", e.y_grid),
                    ("spawntype", e.spawn_type),
                    ("twosidedtex", e.two_sided_texture),
                    ("loop", e.looping),
                ] {
                    let _ = writeln!(out, "  {word} {}", v as i32);
                }
                for (word, v) in [
                    ("update", &e.update),
                    ("render", &e.render),
                    ("blend", &e.blend),
                    ("texture", &e.texture),
                    ("chunkName", &e.chunk_name),
                    ("m_sDepthTextureName", &e.depth_texture),
                ] {
                    if !v.is_empty() {
                        let _ = writeln!(out, "  {word} {v}");
                    }
                }
                let _ = writeln!(out, "  renderorder {}", e.render_order as i16);
                let _ = writeln!(out, "  m_bFrameBlending {}", u8::from(e.frame_blending));
                for (word, bit) in [
                    ("p2p", 0x1),
                    ("p2p_sel", 0x2),
                    ("affectedByWind", 0x4),
                    ("m_isTinted", 0x8),
                    ("bounce", 0x10),
                    ("inherit", 0x40),
                    ("inheritvel", 0x80),
                    ("inherit_local", 0x100),
                    ("splat", 0x200),
                    ("inherit_part", 0x400),
                    ("depth_texture", 0x800),
                ] {
                    if e.flags & bit != 0 {
                        let _ = writeln!(out, "  {word} 1");
                    }
                }
                let random = u32::from(e.flags & 0x20 != 0) | u32::from(e.flags & 0x1000 != 0) << 1;
                if random != 0 {
                    let _ = writeln!(out, "  random {random}");
                }
            }
            Part::Reference(r) => {
                if !r.model.is_empty() {
                    let _ = writeln!(out, "  refModel {}", r.model);
                }
                let _ = writeln!(out, "  reattachable {}", r.reattachable as i32);
            }
            Part::Mesh(mesh) => mesh_text(out, node, mesh, &model.names),
            Part::None => {}
        }
    }
    let _ = writeln!(out, "endnode");
}

/// The model as text.
pub fn write_ascii(model: &Model) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# written by tsl-formats");
    let _ = writeln!(out, "newmodel {}", model.name);
    let _ = writeln!(out, "setsupermodel {} {}", model.name, model.supermodel.as_deref().unwrap_or("NULL"));
    let _ = writeln!(out, "classification {}", model.classification);
    let _ = writeln!(out, "subclassification {}", model.subclassification);
    let _ = writeln!(out, "ignorefog {}", u8::from(!model.affected_by_fog));
    let _ = writeln!(out, "setanimationscale {}", f(model.animation_scale));
    if let Some(head) = model.head_root.filter(|&h| h != 0).and_then(|h| model.nodes.get(h)) {
        let _ = writeln!(out, "headlink {}", head.name);
    }
    let _ = writeln!(out, "beginmodelgeom {}", model.name);
    let _ = writeln!(out, "  bmin {}", v3(model.bounding_box[0]));
    let _ = writeln!(out, "  bmax {}", v3(model.bounding_box[1]));
    let _ = writeln!(out, "  radius {}", f(model.radius));
    for (i, _) in model.walk() {
        node_text(&mut out, model, &model.nodes, i, false);
    }
    let _ = writeln!(out, "endmodelgeom {}", model.name);
    for anim in &model.animations {
        let _ = writeln!(out, "newanim {} {}", anim.name, model.name);
        let _ = writeln!(out, "  length {}", f(anim.length));
        let _ = writeln!(out, "  transtime {}", f(anim.transition));
        if !anim.root.is_empty() {
            let _ = writeln!(out, "  animroot {}", anim.root);
        }
        for e in &anim.events {
            let _ = writeln!(out, "  event {} {}", f(e.time), e.name);
        }
        for (i, _) in walk(&anim.nodes) {
            node_text(&mut out, model, &anim.nodes, i, true);
        }
        let _ = writeln!(out, "doneanim {} {}", anim.name, model.name);
    }
    let _ = writeln!(out, "donemodel {}", model.name);
    out
}

/// One category of the round trip's comparison: how many items were compared, how many differ,
/// and the first difference.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    pub compared: usize,
    pub different: usize,
    pub example: Option<String>,
}

/// The round trip's comparison of a binary model with its text read back, by category.
#[derive(Debug, Default)]
pub struct RoundTrip {
    pub categories: std::collections::BTreeMap<&'static str, Tally>,
}

impl RoundTrip {
    fn check(&mut self, category: &'static str, same: bool, what: impl FnOnce() -> String) {
        let t = self.categories.entry(category).or_default();
        t.compared += 1;
        if !same {
            t.different += 1;
            if t.example.is_none() {
                t.example = Some(what());
            }
        }
    }

    /// Adds another model's counts.
    pub fn merge(&mut self, other: &RoundTrip, model: &str) {
        for (k, t) in &other.categories {
            let mine = self.categories.entry(k).or_default();
            mine.compared += t.compared;
            mine.different += t.different;
            if mine.example.is_none() {
                mine.example = t.example.as_ref().map(|e| format!("{model}: {e}"));
            }
        }
    }
}

/// Within `n` units in the last place, part by part.
fn ulps(a: &[f32], b: &[f32], n: i64) -> bool {
    let key = |x: f32| {
        let b = x.to_bits() as i32 as i64;
        if b < 0 { i64::from(i32::MIN) - b } else { b }
    };
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (key(*x) - key(*y)).abs() <= n)
}

fn bits(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

/// Two rotations within `eps` of each other, either sign.
fn same_rotation(a: &[f32], b: &[f32], eps: f32) -> bool {
    a.len() == b.len()
        && (a.iter().zip(b).all(|(x, y)| (x - y).abs() <= eps) || a.iter().zip(b).all(|(x, y)| (x + y).abs() <= eps))
}

fn compare_controllers(rt: &mut RoundTrip, name: &str, a: &[Controller], b: &[Controller]) {
    rt.check("controllers: count", a.len() == b.len(), || format!("{name}: {} vs {}", a.len(), b.len()));
    for (x, y) in a.iter().zip(b) {
        let head = x.kind == y.kind && x.target == y.target && x.columns == y.columns && bits(&x.times) == bits(&y.times);
        rt.check("controllers: kind, target, columns, times", head, || {
            format!(
                "{name} kind {}: target {:#x}/{:#x} columns {:#x}/{:#x} keys {}/{}",
                x.kind,
                x.target,
                y.target,
                x.columns,
                y.columns,
                x.keys(),
                y.keys()
            )
        });
        if !head {
            continue;
        }
        if x.kind == Controller::ORIENTATION && !x.is_bezier() {
            let eps = if x.is_packed() { 2.5e-3 } else { 2e-6 };
            let close = x.values.len() == y.values.len() && (0..x.keys()).all(|i| same_rotation(x.key(i), y.key(i), eps));
            rt.check("controllers: orientation values (through axis-angle)", close, || {
                format!("{name}: {:?} vs {:?}", &x.values[..x.values.len().min(4)], &y.values[..y.values.len().min(4)])
            });
            if x.is_packed() {
                rt.check("controllers: packed words exact", x.packed_words == y.packed_words, || name.to_string());
            }
        } else {
            rt.check("controllers: values exact", bits(&x.values) == bits(&y.values), || format!("{name} kind {}", x.kind));
        }
    }
}

fn compare_nodes(rt: &mut RoundTrip, model: bool, a: &[Node], b: &[Node]) {
    let tree = |n: &[Node]| n.iter().map(|x| (x.name.to_ascii_lowercase(), x.parent, x.children.clone())).collect::<Vec<_>>();
    let category = if model { "model nodes: tree (names, parents, children)" } else { "animation nodes: tree" };
    rt.check(category, tree(a) == tree(b), || format!("{} vs {} nodes", a.len(), b.len()));
    if a.len() != b.len() {
        return;
    }
    for (x, y) in a.iter().zip(b) {
        let n = &x.name;
        if model {
            rt.check("model nodes: type", x.flags == y.flags, || format!("{n}: {:#x} vs {:#x}", x.flags, y.flags));
            rt.check("model nodes: name index", x.name_index == y.name_index, || format!("{n}: {} vs {}", x.name_index, y.name_index));
            rt.check("model nodes: supernode", x.supernode == y.supernode, || format!("{n}: {} vs {}", x.supernode, y.supernode));
            rt.check("model nodes: position", bits(&x.position) == bits(&y.position), || format!("{n}: {:?} vs {:?}", x.position, y.position));
            rt.check("model nodes: orientation (through axis-angle)", same_rotation(&x.orientation, &y.orientation, 2e-6), || {
                format!("{n}: {:?} vs {:?}", x.orientation, y.orientation)
            });
        } else {
            rt.check("animation nodes: type", x.flags == y.flags, || format!("{n}: {:#x} vs {:#x}", x.flags, y.flags));
            rt.check("animation nodes: name index", x.name_index == y.name_index, || format!("{n}: {} vs {}", x.name_index, y.name_index));
        }
        compare_controllers(rt, n, &x.controllers, &y.controllers);
        match (&x.part, &y.part) {
            (Part::Light(p), Part::Light(q)) => rt.check("lights", p == q, || n.to_string()),
            (Part::Emitter(p), Part::Emitter(q)) => rt.check("emitters", p == q, || format!("{n}: {p:?} vs {q:?}")),
            (Part::Reference(p), Part::Reference(q)) => rt.check("references", p == q, || n.to_string()),
            (Part::Mesh(p), Part::Mesh(q)) => compare_mesh(rt, n, x.flags, p, q),
            (Part::None, Part::None) => {}
            _ if !model => {}
            _ => rt.check("model nodes: part", false, || n.to_string()),
        }
    }
}

type Settings = (
    [String; 2],
    Vec<u32>,
    Vec<u32>,
    u32,
    (bool, bool, bool, bool, bool, bool),
    (bool, u16, u16, bool),
    bool,
);

fn settings(m: &Mesh) -> Settings {
    (
        m.textures.clone(),
        bits(&m.diffuse),
        bits(&m.ambient),
        m.transparency_hint,
        (m.lightmapped, m.rotate_texture, m.background_geometry, m.shadow, m.beaming, m.render),
        (m.dirt_enabled, m.dirt_texture, m.dirt_coordinate_space, m.hide_in_holograms),
        m.animate_uv,
    )
}

fn compare_mesh(rt: &mut RoundTrip, n: &str, flags: u16, a: &Mesh, b: &Mesh) {
    rt.check("meshes: settings (textures, colours, flags)", settings(a) == settings(b), || {
        format!("{n}: {:?} vs {:?}", settings(a), settings(b))
    });
    if flags & (NODE_SKIN | NODE_SABER | NODE_ANIM) != 0 {
        if let (MeshKind::Lightsaber(p), MeshKind::Lightsaber(q)) = (&a.kind, &b.kind) {
            let carried = |s: &Lightsaber| (bits(&s.positions.concat()), bits(&s.uvs.concat()));
            rt.check("lightsabers: positions and texture coordinates", carried(p) == carried(q), || n.to_string());
            // The finishing takes the j-th smoothed corner's normal for vertex j.
            rt.check("lightsabers: normals", bits(&p.normals.concat()) == bits(&q.normals.concat()), || n.to_string());
        }
        if let (MeshKind::Skin(p), MeshKind::Skin(q)) = (&a.kind, &b.kind) {
            let same = bits(&p.tbones.concat()) == bits(&q.tbones.concat()) && p.bone_constants == q.bone_constants;
            rt.check("skins: tbone_ref_inv, boneconstantindices", same, || n.to_string());
            let close = p.qbones.len() == q.qbones.len() && p.qbones.iter().zip(&q.qbones).all(|(x, y)| same_rotation(x, y, 2e-6));
            rt.check("skins: qbone_ref_inv (through axis-angle)", close, || n.to_string());
        }
        return;
    }
    rt.check("meshes: vertex count", a.vertices.len() == b.vertices.len(), || format!("{n}: {} vs {}", a.vertices.len(), b.vertices.len()));
    rt.check("meshes: face count", a.faces.len() == b.faces.len(), || format!("{n}: {} vs {}", a.faces.len(), b.faces.len()));
    if a.vertices.len() == b.vertices.len() {
        rt.check("meshes: vertex positions in order", bits(&a.vertices.concat()) == bits(&b.vertices.concat()), || n.to_string());
        let normals = |m: &Mesh| bits(&m.vertex_data.normals.concat());
        rt.check("meshes: vertex normals", normals(a) == normals(b), || {
            let (x, y) = (&a.vertex_data.normals, &b.vertex_data.normals);
            let i = x.iter().zip(y).position(|(p, q)| bits(p) != bits(q)).unwrap_or(0);
            format!("{n} vertex {i}: {:?} vs {:?}", x.get(i), y.get(i))
        });
        rt.check("meshes: vertex normals within 4 ulps", ulps(&a.vertex_data.normals.concat(), &b.vertex_data.normals.concat(), 4), || n.to_string());
        let uv = |m: &Mesh| m.vertex_data.uvs.iter().map(|u| bits(&u.concat())).collect::<Vec<_>>();
        rt.check("meshes: texture coordinates", uv(a) == uv(b), || n.to_string());
    }
    if a.faces.len() == b.faces.len() {
        let pairs = || a.faces.iter().zip(&b.faces);
        rt.check("faces: vertex indices", pairs().all(|(x, y)| x.vertices == y.vertices), || n.to_string());
        rt.check("faces: materials", pairs().all(|(x, y)| x.material == y.material), || n.to_string());
        let plane = |x: &Face, y: &Face| bits(&x.normal) == bits(&y.normal) && x.distance.to_bits() == y.distance.to_bits();
        rt.check("faces: plane normal and distance", pairs().all(|(x, y)| plane(x, y)), || {
            let i = pairs().position(|(x, y)| !plane(x, y)).unwrap_or(0);
            format!("{n} face {i}: {:?} {} vs {:?} {}", a.faces[i].normal, a.faces[i].distance, b.faces[i].normal, b.faces[i].distance)
        });
        let near = |x: &Face, y: &Face| ulps(&x.normal, &y.normal, 4) && ulps(&[x.distance], &[y.distance], 4);
        rt.check("faces: plane within 4 ulps", pairs().all(|(x, y)| near(x, y)), || n.to_string());
        rt.check("faces: adjacency", pairs().all(|(x, y)| x.adjacent == y.adjacent), || n.to_string());
    }
    rt.check("meshes: bounding box", bits(&a.bounding_box.concat()) == bits(&b.bounding_box.concat()), || {
        format!("{n}: {:?} vs {:?}", a.bounding_box, b.bounding_box)
    });
    rt.check("meshes: average", bits(&a.average) == bits(&b.average), || format!("{n}: {:?} vs {:?}", a.average, b.average));
    let near = |m: &Mesh| [m.average.to_vec(), vec![m.radius, m.total_area]].concat();
    rt.check("meshes: average, radius, area within 4 ulps", ulps(&near(a), &near(b), 4), || n.to_string());
    rt.check("meshes: radius", a.radius.to_bits() == b.radius.to_bits(), || format!("{n}: {} vs {}", a.radius, b.radius));
    rt.check("meshes: total area", a.total_area.to_bits() == b.total_area.to_bits(), || format!("{n}: {} vs {}", a.total_area, b.total_area));
    rt.check("meshes: index lists", a.index_lists == b.index_lists, || n.to_string());
    let lay = |m: &Mesh| (m.layout.stride, m.layout.flags, m.layout.position, m.layout.normal, m.layout.uv, m.texture_count);
    rt.check("meshes: MDX layout and texture count", lay(a) == lay(b), || format!("{n}: {:?} vs {:?}", lay(a), lay(b)));
    rt.check("meshes: MDX offset", a.mdx_offset == b.mdx_offset, || format!("{n}: {} vs {}", a.mdx_offset, b.mdx_offset));
    match (&a.kind, &b.kind) {
        (MeshKind::Dangly(p), MeshKind::Dangly(q)) => {
            rt.check("dangly: constraints", bits(&p.constraints) == bits(&q.constraints), || n.to_string());
            let params = |d: &Dangly| bits(&[d.displacement, d.tightness, d.period]);
            rt.check("dangly: displacement, tightness, period", params(p) == params(q), || n.to_string());
        }
        (MeshKind::Aabb(p), MeshKind::Aabb(q)) => rt.check("walkmesh AABB trees", p == q, || n.to_string()),
        _ => {}
    }
}

/// Compares a binary model with the same model written as text and read back.
pub fn compare(a: &Model, b: &Model) -> RoundTrip {
    let mut rt = RoundTrip::default();
    type Head = (String, u8, u8, bool, Option<String>, u32, Option<usize>);
    let head = |m: &Model| -> Head {
        (
            m.name.to_ascii_lowercase(),
            m.classification,
            m.subclassification,
            m.affected_by_fog,
            m.supermodel.clone(),
            m.animation_scale.to_bits(),
            m.head_root,
        )
    };
    rt.check("model header (name, classes, fog, supermodel, scale, head)", head(a) == head(b), || format!("{:?} vs {:?}", head(a), head(b)));
    let bounds = |m: &Model| (bits(&m.bounding_box.concat()), m.radius.to_bits());
    rt.check("model bounds and radius", bounds(a) == bounds(b), || format!("radius {} vs {}", a.radius, b.radius));
    let lower = |v: &[String]| v.iter().map(|s| s.to_ascii_lowercase()).collect::<Vec<_>>();
    rt.check("model name table", lower(&a.names) == lower(&b.names), || format!("{} vs {} names", a.names.len(), b.names.len()));
    rt.check("model node count", a.node_count == b.node_count, || format!("{} vs {}", a.node_count, b.node_count));
    rt.check("model MDX extent", a.mdx_size == b.mdx_size, || format!("{} vs {}", a.mdx_size, b.mdx_size));
    compare_nodes(&mut rt, true, &a.nodes, &b.nodes);
    rt.check("animations: count", a.animations.len() == b.animations.len(), String::new);
    for (x, y) in a.animations.iter().zip(&b.animations) {
        let head = |m: &Animation| (m.name.clone(), m.length.to_bits(), m.transition.to_bits(), m.root.clone(), m.events.clone());
        rt.check("animations: name, length, transition, root, events", head(x) == head(y), || x.name.clone());
        rt.check("animations: node count", x.node_count == y.node_count, || format!("{}: {} vs {}", x.name, x.node_count, y.node_count));
        compare_nodes(&mut rt, false, &x.nodes, &y.nodes);
    }
    rt
}
