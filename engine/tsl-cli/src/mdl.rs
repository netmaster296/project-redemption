//! `tsl mdl`: model summaries (binary or ASCII), OBJ export, a check of every model in the install, and
//! `tsl mdl ascii`: an ASCII model read the game's way (tsl-formats' mdl/ascii.rs), a model written as
//! text, and the round trip of every model in the install through text.
//!
//! A model named by resref is found in override/, then the BIFs, then the first module
//! archive that has it; its.mdx is taken from the same place.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use tsl_anim::{
    AnimEventToken, AnimPackManifest, BoneMask, ClipMetadataCatalog, RootMotionCurve, TwoDaPatch,
    is_stance_loop_clip, validate_mdl_ascii_31, validate_mdl_name,
};
use tsl_formats::twoda::TwoDA;
use tsl_formats::mdl::{
    Controller, Game, Mesh, MeshKind, Model, NODE_HEADER, Node, Part, controller_name, node_type_name,
    transform_direction, transform_point,
};
use tsl_formats::{Archive, Install, ResType};

type CliResult<T = ()> = Result<T, Box<dyn Error>>;

const MAX_EXAMPLES: usize = 8;

pub fn run(install: &Install, args: &[String]) -> CliResult {
    let arg = |i: usize| args.get(i).map(String::as_str);
    match arg(0) {
        Some("check") => check(install),
        Some("check-anim") => check_anim_with_install(Some(install), &args[1..]),
        Some("check-pack") => check_pack_with_install(Some(install), &args[1..]),
        Some("ascii") => ascii(install, &args[1..]),
        Some("obj") => {
            let (model, name) = load(install, arg(1).ok_or(crate::USAGE)?)?;
            let out = PathBuf::from(arg(2).ok_or(crate::USAGE)?);
            let (vertices, faces) = write_obj(&model, &out)?;
            println!("wrote {} ({name}: {vertices} vertices, {faces} faces)", out.display());
            Ok(())
        }
        Some(target) => {
            let (model, name) = load(install, target)?;
            summary(&model, &name);
            Ok(())
        }
        None => Err(crate::USAGE.into()),
    }
}

fn restype(ext: &str) -> ResType {
    ResType::from_extension(ext).expect("an extension in ResType's table")
}

/// A model from a file (with the .mdx beside it, if there is one) or by resref.
fn load(install: &Install, target: &str) -> CliResult<(Model, String)> {
    let path = Path::new(target);
    if path.is_file() {
        let mdl = fs::read(path)?;
        let mdx = fs::read(path.with_extension("mdx")).unwrap_or_default();
        return Ok((Model::load(&mdl, &mdx)?, path.display().to_string()));
    }
    let name = target.strip_suffix(".mdl").unwrap_or(target).to_ascii_lowercase();
    let missing = || format!("no {name}.mdl in override/, the BIFs or the modules");
    let (model, place) = find(install, &name)?.ok_or_else(missing)?;
    Ok((model, format!("{name}.mdl ({place})")))
}

/// A model's files as found: the MDL, the MDX if it was beside it, and where.
struct Found {
    mdl: Vec<u8>,
    mdx: Option<Vec<u8>>,
    place: String,
}

/// Standalone `mdl` commands operating on local files without requiring a KOTOR II install.
pub fn run_standalone(args: &[String]) -> CliResult {
    let arg = |i: usize| args.get(i).map(String::as_str);
    match arg(0) {
        Some("ascii") => {
            let file = arg(1).ok_or(crate::USAGE)?;
            let text = fs::read(file)?;
            let model = Model::parse_ascii(&text)?;
            summary(&model, file);
            Ok(())
        }
        Some("obj") => {
            let (model, name) = load_optional_install(None, arg(1).ok_or(crate::USAGE)?)?;
            let out = PathBuf::from(arg(2).ok_or(crate::USAGE)?);
            let (vertices, faces) = write_obj(&model, &out)?;
            println!("wrote {} ({name}: {vertices} vertices, {faces} faces)", out.display());
            Ok(())
        }
        Some(target) => {
            let (model, name) = load_optional_install(None, target)?;
            summary(&model, &name);
            Ok(())
        }
        None => Err(crate::USAGE.into()),
    }
}

/// The MDL and MDX bytes of `name`, and where they were found.
fn find(install: &Install, name: &str) -> CliResult<Option<(Model, String)>> {
    let loose = tsl_formats::install::resolve_path_ci(&install.root, &format!("override/{name}.mdl"));
    let found = if loose.is_file() {
        let mdx = fs::read(tsl_formats::install::resolve_existing_ci(&loose.with_extension("mdx"))).ok();
        Found { mdl: fs::read(&loose)?, mdx, place: "override".into() }
    } else if let Some(found) = install.bifs.iter().find_map(|bif| from_archive(bif, name).transpose()) {
        found?
    } else {
        let mut found = None;
        for path in install.archive_paths()? {
            found = from_archive(&Archive::open(&path)?, name)?;
            if found.is_some() {
                break;
            }
        }
        let Some(found) = found else { return Ok(None) };
        found
    };
    let (mdx, place) = match found.mdx {
        Some(mdx) => (mdx, found.place),
        None => match fallback_mdx(install, name)? {
            Some((mdx, from)) => (mdx, format!("{}, .mdx from {from}", found.place)),
            None => (Vec::new(), format!("{}, no .mdx", found.place)),
        },
    };
    Ok(Some((Model::parse(&found.mdl, &mdx)?, place)))
}

/// The model in `archive`, with its MDX if the archive has one too.
fn from_archive(archive: &Archive, name: &str) -> CliResult<Option<Found>> {
    let Some(entry) = archive.find(name, restype("mdl")) else { return Ok(None) };
    let mdx = archive.find(name, restype("mdx")).map(|e| archive.read(e)).transpose()?;
    Ok(Some(Found { mdl: archive.read(entry)?, mdx, place: file_name(archive.path()) }))
}

/// The.mdx for a model whose own folder or archive lacks one. The engine looks the two up
/// separately, so it uses whichever.mdx the resource manager finds
/// first: override/, then the loaded module (unknown here), then the BIFs.
pub fn fallback_mdx(install: &Install, name: &str) -> CliResult<Option<(Vec<u8>, &'static str)>> {
    let loose = tsl_formats::install::resolve_path_ci(&install.root, &format!("override/{name}.mdx"));
    if loose.is_file() {
        return Ok(Some((fs::read(loose)?, "override")));
    }
    Ok(install.bif_resource(name, restype("mdx"))?.map(|mdx| (mdx, "the BIFs")))
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn show(v: [f32; 3]) -> String {
    format!("({:.3}, {:.3}, {:.3})", v[0], v[1], v[2])
}

fn summary(model: &Model, name: &str) {
    let game = match model.game {
        Game::Kotor1 => "KOTOR I layout",
        Game::Kotor2 => "KOTOR II layout",
    };
    println!("{name}: model {:?}, {game}", model.name);
    println!(
        "  classification {:#x}, supermodel {}, animation scale {}, radius {}, fog {}",
        model.classification,
        model.supermodel.as_deref().unwrap_or("none"),
        model.animation_scale,
        model.radius,
        model.affected_by_fog
    );
    println!("  bounds {} to {}", show(model.bounding_box[0]), show(model.bounding_box[1]));
    let meshes = model.nodes.iter().filter(|n| n.mesh().is_some()).count();
    println!("  {} nodes ({meshes} meshes), {} names, {} animations", model.nodes.len(), model.names.len(), model.animations.len());
    for (i, depth) in model.walk() {
        let node = &model.nodes[i];
        println!("  {}{} {}{}", "  ".repeat(depth), node.type_name(), node.name, describe(node));
    }
    for anim in &model.animations {
        let events: Vec<String> = anim.events.iter().map(|e| format!("{} at {:.2}", e.name, e.time)).collect();
        let events = if events.is_empty() { String::new() } else { format!("; events: {}", events.join(", ")) };
        println!(
            "  animation {}: {:.3}s, transition {:.3}s, root {}, {} nodes{events}",
            anim.name,
            anim.length,
            anim.transition,
            anim.root,
            anim.nodes.len()
        );
    }
    for problem in model.check() {
        println!("  PROBLEM {problem}");
    }
    let unmatched = model.unmatched_animation_nodes();
    if !unmatched.is_empty() {
        let names: BTreeSet<&str> = unmatched.iter().map(|(_, node)| *node).collect();
        println!("  animation nodes naming no model node: {}", names.into_iter().collect::<Vec<_>>().join(", "));
    }
}

/// What follows a node's name in the summary.
fn describe(node: &Node) -> String {
    let mut out = String::new();
    match &node.part {
        Part::Mesh(mesh) => {
            let _ = write!(out, ": {} vertices, {} faces", mesh.vertices.len(), mesh.faces.len());
            let textures: Vec<&str> =
                mesh.textures.iter().map(String::as_str).filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("NULL")).collect();
            if !textures.is_empty() {
                let _ = write!(out, ", textures {}", textures.join(" "));
            }
            match &mesh.kind {
                MeshKind::Skin(skin) => {
                    let bones = skin.bone_map.iter().filter(|&&b| b >= 0.0).count();
                    let _ = write!(out, ", {bones} bones");
                }
                MeshKind::Dangly(dangly) => {
                    let _ = write!(out, ", displacement {} tightness {} period {}", dangly.displacement, dangly.tightness, dangly.period);
                }
                MeshKind::Aabb(tree) => {
                    let _ = write!(out, ", {} AABB nodes", tree.len());
                }
                MeshKind::AnimMesh(anim) => {
                    let _ = write!(out, ", sample period {}, {} sampled vertices", anim.sample_period, anim.vertex_sets.len());
                }
                MeshKind::TriMesh | MeshKind::Lightsaber(_) => {}
            }
            if !mesh.render {
                out.push_str(", not rendered");
            }
        }
        Part::Light(light) => {
            let _ = write!(out, ": priority {}, flare radius {}", light.priority, light.flare_radius);
        }
        Part::Emitter(emitter) => {
            let _ = write!(out, ": {} {} {} texture {}", emitter.update, emitter.render, emitter.blend, emitter.texture);
        }
        Part::Reference(reference) => {
            let _ = write!(out, ": model {}", reference.model);
        }
        Part::None => {}
    }
    let animated: Vec<String> = node
        .controllers
        .iter()
        .filter(|c| c.keys() > 1)
        .map(|c| controller_name(node.flags, c.kind).map_or(c.kind.to_string(), str::to_string))
        .collect();
    if !animated.is_empty() {
        let _ = write!(out, " [keys: {}]", animated.join(", "));
    }
    out
}

/// Writes the model's rendered meshes to a Wavefront OBJ, one group per mesh, positions
/// moved into model space by each node's rest position and orientation. Returns the
/// vertex and face counts.
fn write_obj(model: &Model, out: &Path) -> CliResult<(usize, usize)> {
    let mut obj = format!("# {} (exported by redemption-cli mdl obj)\n", model.name);
    let (mut v_base, mut vt_base, mut vn_base, mut faces) = (1usize, 1usize, 1usize, 0usize);
    for (i, node) in model.nodes.iter().enumerate() {
        let Some(mesh) = node.mesh() else { continue };
        if mesh.faces.is_empty() || mesh.vertices.is_empty() || matches!(mesh.kind, MeshKind::Aabb(_)) {
            continue;
        }
        let transform = model.node_transform(i);
        let _ = writeln!(obj, "g {}", node.name);
        if let Some(texture) = mesh.textures.first().filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("NULL")) {
            let _ = writeln!(obj, "usemtl {texture}");
        }
        let count = mesh.vertices.len();
        for &v in &mesh.vertices {
            let [x, y, z] = transform_point(&transform, v);
            let _ = writeln!(obj, "v {x} {y} {z}");
        }
        let uvs = &mesh.vertex_data.uvs[0];
        let has_uv = uvs.len() == count;
        if has_uv {
            for uv in uvs {
                let _ = writeln!(obj, "vt {} {}", uv[0], uv[1]);
            }
        }
        let normals = &mesh.vertex_data.normals;
        let has_vn = normals.len() == count;
        if has_vn {
            for &n in normals {
                let [x, y, z] = transform_direction(&transform, n);
                let _ = writeln!(obj, "vn {x} {y} {z}");
            }
        }
        for face in &mesh.faces {
            if face.vertices.iter().any(|&v| v as usize >= count) {
                continue;
            }
            let corner = |idx: u16| {
                let idx = idx as usize;
                let v = v_base + idx;
                match (has_uv, has_vn) {
                    (true, true) => format!("{v}/{}/{}", vt_base + idx, vn_base + idx),
                    (true, false) => format!("{v}/{}", vt_base + idx),
                    (false, true) => format!("{v}//{}", vn_base + idx),
                    (false, false) => v.to_string(),
                }
            };
            let [a, b, c] = face.vertices.map(corner);
            let _ = writeln!(obj, "f {a} {b} {c}");
            faces += 1;
        }
        v_base += count;
        if has_uv {
            vt_base += count;
        }
        if has_vn {
            vn_base += count;
        }
    }
    fs::write(out, obj)?;
    Ok((v_base - 1, faces))
}


/// Parses every model in the install (BIFs, module archives, override/) and reports node
/// types, the function-pointer words, MDX row layouts and controller forms, and every
/// model that breaks a rule the game's own files keep.
fn check(install: &Install) -> CliResult {
    let start = Instant::now();
    let mut survey = Survey::default();
    for bif in &install.bifs {
        survey.archive(install, bif);
    }
    for path in install.archive_paths()? {
        match Archive::open(&path) {
            Ok(archive) => survey.archive(install, &archive),
            Err(e) => survey.failures.push(format!("{}: {e}", path.display())),
        }
    }
    for path in install.override_paths()? {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mdl")) {
            let name = path.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let mdx = fs::read(path.with_extension("mdx")).ok();
            survey.model(install, format!("override/{}", file_name(&path)), &name, &fs::read(&path)?, mdx);
        }
    }
    survey.report(start);
    match survey.failures.len() {
        0 => Ok(()),
        n => Err(format!("{n} models failed to parse").into()),
    }
}

#[derive(Default)]
struct Survey {
    parsed: usize,
    ascii: Vec<String>,
    failures: Vec<String>,
    model_nodes: BTreeMap<u16, usize>,
    animation_nodes: BTreeMap<u16, usize>,
    animations: usize,
    events: usize,
    vertices: usize,
    faces: usize,
    /// Function-pointer words by header ("model", "animation", or the mesh's node type).
    pointers: BTreeMap<(&'static str, [u32; 2]), usize>,
    /// Classification -> (count, a few model names).
    classifications: BTreeMap<u8, (usize, Vec<String>)>,
    /// MDX row (flags, stride) -> count.
    layouts: BTreeMap<(u32, u32), usize>,
    /// Controller name and form -> count.
    controllers: BTreeMap<String, usize>,
    oddities: BTreeMap<&'static str, Oddity>,
}

/// Models breaking one rule: how many, how many of those are in the BIFs (the game's own
/// files, rather than mods), and the first few.
#[derive(Default)]
struct Oddity {
    count: usize,
    in_bifs: usize,
    examples: Vec<String>,
}

impl Survey {
    fn odd(&mut self, rule: &'static str, example: String) {
        let oddity = self.oddities.entry(rule).or_default();
        oddity.count += 1;
        oddity.in_bifs += usize::from(example.split('/').next().is_some_and(|c| c.ends_with(".bif")));
        if oddity.examples.len() < MAX_EXAMPLES {
            oddity.examples.push(example);
        }
    }

    fn archive(&mut self, install: &Install, archive: &Archive) {
        for entry in archive.entries.iter().filter(|e| e.restype == restype("mdl")) {
            let where_ = format!("{}/{}", file_name(archive.path()), entry.file_name());
            match from_archive(archive, entry.resref.as_str()) {
                Ok(Some(found)) => self.model(install, where_, entry.resref.as_str(), &found.mdl, found.mdx),
                Ok(None) => {}
                Err(e) => self.failures.push(format!("{where_}: {e}")),
            }
        }
    }

    /// A model and the .mdx beside it, if there is one; if not, the one the engine would use.
    fn model(&mut self, install: &Install, where_: String, name: &str, mdl: &[u8], mdx: Option<Vec<u8>>) {
        if mdl.first().is_some_and(|&b| b != 0) {
            return self.ascii.push(where_);
        }
        let mdx = match mdx {
            Some(mdx) => mdx,
            None => match fallback_mdx(install, name) {
                Ok(found) => {
                    if let Some((_, from)) = &found {
                        self.odd("MDX not beside the MDL", format!("{where_}: .mdx from {from}"));
                    }
                    found.map(|(mdx, _)| mdx).unwrap_or_default()
                }
                Err(e) => return self.failures.push(format!("{where_}: {e}")),
            },
        };
        match Model::parse(mdl, &mdx) {
            Ok(model) => self.parsed_model(&where_, &model, mdl, &mdx),
            Err(e) => self.failures.push(format!("{where_}: {e}")),
        }
    }

    fn parsed_model(&mut self, name: &str, model: &Model, mdl: &[u8], mdx: &[u8]) {
        self.parsed += 1;
        let declared_mdx = mdl.get(8..12).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
        if declared_mdx != mdx.len() {
            self.odd("MDX size differs from the wrapper's", format!("{name}: {} vs {declared_mdx}", mdx.len()));
        }
        *self.pointers.entry(("model", model.function_pointers)).or_default() += 1;
        let class = self.classifications.entry(model.classification).or_default();
        class.0 += 1;
        if class.1.len() < 4 {
            class.1.push(model.name.to_ascii_lowercase());
        }
        for problem in model.check() {
            self.odd("mesh check() problem", format!("{name}: {problem}"));
        }
        for (anim, node) in model.unmatched_animation_nodes() {
            self.odd("animation node naming no model node", format!("{name}: {anim}/{node}"));
        }
        match model.head_root {
            Some(0) => {}
            Some(head) => self.odd("head root is not the root node", format!("{name}: {}", model.nodes[head].name)),
            None => self.odd("no head root", name.to_string()),
        }
        if model.unknown != 0 || model.child_model_count != 0 {
            let values = format!("{} {}", model.unknown, model.child_model_count);
            self.odd("model header byte 0x52 or child model count nonzero", format!("{name}: {values}"));
        }
        let (nodes, names) = (model.nodes.len(), model.names.len());
        let max_supernode = model.nodes.iter().map(|n| n.supernode as usize).max().unwrap_or(0);
        let count = model.node_count as usize;
        if model.supermodel.is_none() && count != nodes {
            self.odd("node count is not the nodes' (no supermodel)", format!("{name}: {count} vs {nodes}"));
        }
        if model.supermodel.is_some() && count <= max_supernode {
            self.odd("node count not above every supernode number", format!("{name}: {count} vs {max_supernode}"));
        }
        if names != nodes {
            self.odd("more names than nodes", format!("{name}: {names} vs {nodes}"));
        }
        for node in &model.nodes {
            *self.model_nodes.entry(node.flags).or_default() += 1;
            if node.mesh().is_some_and(|m| m.rotate_texture) {
                self.odd("mesh with rotatetexture set", format!("{name}: {}", node.name));
            }
            if model.supermodel.is_none() && node.supernode != node.name_index {
                self.odd("supernode differs from name index (no supermodel)", format!("{name}: {}", node.name));
            }
            self.node(name, model, node, false);
            if let Some(mesh) = node.mesh() {
                self.mesh(name, model, node, mesh, mdx);
            }
        }
        for anim in &model.animations {
            self.animations += 1;
            self.events += anim.events.len();
            *self.pointers.entry(("animation", anim.function_pointers)).or_default() += 1;
            if anim.node_count as usize != names {
                let counts = format!("{} vs {names}", anim.node_count);
                self.odd("animation node count is not the name count", format!("{name}: {} {counts}", anim.name));
            }
            for node in &anim.nodes {
                *self.animation_nodes.entry(node.flags).or_default() += 1;
                self.node(name, model, node, true);
            }
        }
    }

    fn node(&mut self, name: &str, model: &Model, node: &Node, animation: bool) {
        // Animation nodes are dummies; their keys belong to the model node of the same name.
        let flags = model.find(&node.name).map_or(node.flags, |i| model.nodes[i].flags);
        for c in &node.controllers {
            let named = controller_name(flags, c.kind);
            let label = named.map_or_else(|| format!("{}:{}", type_name(flags), c.kind), str::to_string);
            let form = if c.is_packed() { "packed" } else if c.is_bezier() { "bezier" } else { "linear" };
            let keys = if c.keys() > 1 { "keys" } else { "value" };
            *self.controllers.entry(format!("{label} ({form} {keys})")).or_default() += 1;
            if named.is_none() {
                self.odd("controller type the node type doesn't name", format!("{name}: {} {label}", node.name));
            }
            let target = match c.kind {
                _ if !animation => 0xffff,
                Controller::POSITION => 0x10,
                Controller::ORIENTATION => 0x1c,
                _ => 0xffff,
            };
            if c.target != target {
                self.odd("controller target off the rule", format!("{name}: {} {label} {:#x}", node.name, c.target));
            }
        }
    }

    fn mesh(&mut self, name: &str, model: &Model, node: &Node, mesh: &Mesh, mdx: &[u8]) {
        let node_name = &node.name;
        let layout = &mesh.layout;
        *self.pointers.entry((node.type_name(), mesh.function_pointers)).or_default() += 1;
        *self.layouts.entry((layout.flags, layout.stride)).or_default() += 1;
        self.vertices += mesh.vertices.len();
        self.faces += mesh.faces.len();
        if layout.flags != layout.implied_flags() {
            let flags = format!("{:#x} vs {:#x}", layout.flags, layout.implied_flags());
            self.odd("MDX flags differ from the attributes", format!("{name}: {node_name} {flags}"));
        }
        let data = &mesh.vertex_data;
        if data.positions.is_empty() {
            if !mesh.vertices.is_empty() {
                self.odd("mesh without MDX rows", format!("{name}: {node_name} ({})", node.type_name()));
            }
        } else {
            if data.positions != mesh.vertices {
                self.odd("MDX positions differ from the MDL's", format!("{name}: {node_name}"));
            }
            // One more row follows the mesh's rows: 1e6 for skins, 1e7 for the rest.
            let end = mesh.mdx_offset as usize + mesh.vertices.len() * layout.stride as usize;
            let at = end + layout.position.unwrap_or(0) as usize;
            let float = |b: &[u8], i: usize| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
            let marker = mdx.get(at..at + 12).map(|b| [float(b, 0), float(b, 4), float(b, 8)]);
            let expected = if matches!(mesh.kind, MeshKind::Skin(_)) { 1e6 } else { 1e7 };
            if marker != Some([expected; 3]) {
                self.odd("MDX rows not followed by the end row", format!("{name}: {node_name} {marker:?}"));
            }
        }
        if mesh.index_lists.len() != 1 {
            let counts = format!("{} vertices, {} faces, {} lists", mesh.vertices.len(), mesh.faces.len(), mesh.index_lists.len());
            self.odd("mesh without exactly one index list", format!("{name}: {node_name} ({}) {counts}", node.type_name()));
        }
        match &mesh.kind {
            MeshKind::Skin(skin) => {
                let nodes = model.nodes.len();
                let sizes = [skin.bone_map.len(), skin.qbones.len(), skin.tbones.len(), skin.bone_constants.len()];
                if sizes.iter().any(|&n| n != nodes) {
                    self.odd("skin tables not one entry per node", format!("{name}: {node_name} {sizes:?} vs {nodes}"));
                }
                let bones = skin.bone_map.iter().filter(|&&b| b >= 0.0).count();
                let unmapped = (0..bones.min(16)).find(|&slot| skin.bone_map.get(skin.bones[slot] as usize) != Some(&(slot as f32)));
                if let Some(slot) = unmapped {
                    self.odd("skin bone slot the bone map doesn't map back", format!("{name}: {node_name} slot {slot}"));
                }
                let valid = |b: &&f32| **b == -1.0 || (**b >= 0.0 && b.fract() == 0.0 && (**b as usize) < bones);
                let invalid = data.bone_indices.iter().flatten().filter(|b| !valid(b)).count();
                if invalid > 0 {
                    let what = format!("{invalid} indices, {bones} bones");
                    self.odd("skin vertex naming a bone slot past its bones", format!("{name}: {node_name} {what}"));
                }
                if data.bone_weights.is_empty() {
                    self.odd("skin without bone weights", format!("{name}: {node_name}"));
                }
            }
            MeshKind::Aabb(tree) => {
                let leaves = tree.iter().filter(|n| n.face >= 0).count();
                if leaves != mesh.faces.len() {
                    let counts = format!("{leaves} vs {}", mesh.faces.len());
                    self.odd("AABB leaves differ from the faces", format!("{name}: {node_name} {counts}"));
                }
            }
            MeshKind::Dangly(dangly) => {
                if dangly.constraints.len() != mesh.vertices.len() {
                    self.odd("dangly constraints differ from the vertices", format!("{name}: {node_name}"));
                }
            }
            MeshKind::TriMesh | MeshKind::AnimMesh(_) | MeshKind::Lightsaber(_) => {}
        }
    }

    fn report(&self, start: Instant) {
        let seconds = start.elapsed().as_secs_f64();
        let (parsed, failed, ascii) = (self.parsed, self.failures.len(), self.ascii.len());
        println!("{parsed} binary models parsed, {failed} failed, {ascii} ASCII (not read) in {seconds:.1}s");
        let types = |counts: &BTreeMap<u16, usize>| {
            counts.iter().map(|(&f, n)| format!("{} {n}", type_name(f))).collect::<Vec<_>>().join(", ")
        };
        println!("  model nodes: {}", types(&self.model_nodes));
        println!("  animation nodes: {}", types(&self.animation_nodes));
        println!("  {} animations, {} events; {} mesh vertices, {} faces", self.animations, self.events, self.vertices, self.faces);
        println!("  function-pointer words:");
        for ((header, words), n) in &self.pointers {
            println!("      {header:<10} {:#x} {:#x}  x{n}", words[0], words[1]);
        }
        let classes: Vec<String> =
            self.classifications.iter().map(|(c, (n, names))| format!("{c:#x} x{n} ({})", names.join(" "))).collect();
        println!("  classifications: {}", classes.join(", "));
        let layouts: Vec<String> = self.layouts.iter().map(|((f, s), n)| format!("{f:#x}/{s} x{n}")).collect();
        println!("  MDX rows (flags/stride): {}", layouts.join(", "));
        println!("  controllers:");
        for (controller, n) in &self.controllers {
            println!("      {controller} x{n}");
        }
        for (rule, oddity) in &self.oddities {
            println!("  {rule}: {} ({} in the BIFs)", oddity.count, oddity.in_bifs);
            for example in &oddity.examples {
                println!("      {example}");
            }
        }
        for name in self.ascii.iter().take(MAX_EXAMPLES) {
            println!("  ASCII {name}");
        }
        for failure in self.failures.iter().take(25) {
            println!("  FAIL {failure}");
        }
        if self.failures.len() > 25 {
            println!("  ... {} more failures", self.failures.len() - 25);
        }
    }
}

fn type_name(flags: u16) -> &'static str {
    node_type_name(flags).unwrap_or("?")
}

/// `tsl mdl ascii FILE | write NAME OUT | roundtrip [MAX]`.
fn ascii(install: &Install, args: &[String]) -> CliResult {
    let arg = |i: usize| args.get(i).map(String::as_str);
    match arg(0) {
        Some("write") => {
            let (model, name) = load(install, arg(1).ok_or(crate::USAGE)?)?;
            let out = PathBuf::from(arg(2).ok_or(crate::USAGE)?);
            fs::write(&out, tsl_formats::mdl::write_ascii(&model))?;
            println!("wrote {} ({name} as text)", out.display());
            Ok(())
        }
        Some("roundtrip") => round_trip(install, arg(1).and_then(|n| n.parse().ok()).unwrap_or(usize::MAX)),
        Some(file) => {
            let text = fs::read(file)?;
            let model = Model::parse_ascii(&text)?;
            summary(&model, file);
            Ok(())
        }
        None => Err(crate::USAGE.into()),
    }
}

/// Every binary model of the BIFs and the modules (the first copy of each name) written as text,
/// read back, and compared with the binary reader's model, by category.
fn round_trip(install: &Install, max: usize) -> CliResult {
    let start = Instant::now();
    let mut total = tsl_formats::mdl::RoundTrip::default();
    let mut seen = BTreeSet::new();
    let (mut models, mut failures) = (0usize, Vec::new());
    let mut archives: Vec<Archive> = Vec::new();
    for path in install.archive_paths()? {
        if let Ok(a) = Archive::open(&path) {
            archives.push(a);
        }
    }
    let sources = install.bifs.iter().chain(archives.iter());
    'outer: for archive in sources {
        for entry in archive.entries.iter().filter(|e| e.restype == restype("mdl")) {
            if models >= max {
                break 'outer;
            }
            let name = entry.resref.as_str().to_ascii_lowercase();
            if !seen.insert(name.clone()) {
                continue;
            }
            let Ok(Some(found)) = from_archive(archive, &name) else { continue };
            let mdx = match found.mdx {
                Some(m) => m,
                None => fallback_mdx(install, &name)?.map(|(m, _)| m).unwrap_or_default(),
            };
            let Ok(model) = Model::parse(&found.mdl, &mdx) else { continue };
            models += 1;
            let text = tsl_formats::mdl::write_ascii(&model);
            match Model::parse_ascii(text.as_bytes()) {
                Ok(back) => total.merge(&tsl_formats::mdl::compare_round_trip(&model, &back), &name),
                Err(e) => failures.push(format!("{name}: {e}")),
            }
        }
    }
    println!("{models} models through text in {:.1}s, {} failed to read back", start.elapsed().as_secs_f32(), failures.len());
    for f in failures.iter().take(MAX_EXAMPLES) {
        println!("  FAILED {f}");
    }
    for (category, t) in &total.categories {
        println!("{:>9} compared {:>9} different  {category}", t.compared, t.different);
        if let Some(e) = &t.example {
            println!("            e.g. {}", e.chars().take(200).collect::<String>());
        }
    }
    Ok(())
}

/// Maximum bones permitted per MDL skin mesh (`kMaxBones`).
const MAX_SKIN_BONES: usize = 24;
/// Maximum allowed stance-loop seam position error in millimeters.
const MAX_LOOP_POS_MM: f32 = 0.5;
/// Maximum allowed stance-loop seam rotation error in degrees.
const MAX_LOOP_ROT_DEG: f32 = 0.05;

/// Entry point for `redemption-cli mdl check-anim <path.mdl> [--skeleton <ref.mdl>]`.
/// Works without a KOTOR II install when `<path.mdl>` (and `--skeleton`, if any) are file paths.
pub fn run_check_anim(game: Option<&Path>, args: &[String]) -> CliResult {
    let install = match game {
        Some(dir) if tsl_formats::install::resolve_path_ci(dir, "chitin.key").is_file() => Install::open(dir).ok(),
        _ => None,
    };
    check_anim_with_install(install.as_ref(), args)
}

fn check_anim_with_install(install: Option<&Install>, args: &[String]) -> CliResult {
    let mut target: Option<&str> = None;
    let mut skeleton_arg: Option<&str> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--skeleton" => {
                i += 1;
                skeleton_arg = Some(args.get(i).map(String::as_str).ok_or("missing path/resref after --skeleton")?);
            }
            flag if flag.starts_with("--") => {
                return Err(format!("unknown flag {flag}; usage: redemption-cli mdl check-anim <path.mdl> [--skeleton <ref.mdl>]").into());
            }
            arg => {
                if target.is_some() {
                    return Err(format!("unexpected extra argument {arg}").into());
                }
                target = Some(arg);
            }
        }
        i += 1;
    }
    let target = target.ok_or("usage: redemption-cli mdl check-anim <path.mdl> [--skeleton <ref.mdl>]")?;
    let (model, label) = load_optional_install(install, target)?;
    let skeleton = match skeleton_arg {
        Some(s) => Some(load_optional_install(install, s)?),
        None => None,
    };
    let report = validate_anim_model(&model, skeleton.as_ref().map(|(m, _)| m));
    report.print(&label, &model, skeleton.as_ref().map(|(_, name)| name.as_str()));
    if report.errors.is_empty() {
        Ok(())
    } else {
        Err(format!("check-anim failed with {} error(s)", report.errors.len()).into())
    }
}

/// Entry point for `redemption-cli mdl check-pack <manifest.toml> [--skeleton <ref.mdl|resref>]`.
/// Works with or without a KOTOR II install when `<manifest.toml>` and `--skeleton` are file paths.
pub fn run_check_pack(game: Option<&Path>, args: &[String]) -> CliResult {
    let install = match game {
        Some(dir) if tsl_formats::install::resolve_path_ci(dir, "chitin.key").is_file() => Install::open(dir).ok(),
        _ => None,
    };
    check_pack_with_install(install.as_ref(), args)
}

#[derive(Debug, Default)]
pub struct PackCheckReport {
    pub manifest_version: u32,
    pub packs_checked: usize,
    pub total_clips: usize,
    pub patches_checked: usize,
    pub movesets_checked: usize,
    pub models_checked: usize,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

fn check_pack_with_install(install: Option<&Install>, args: &[String]) -> CliResult {
    let mut manifest_arg: Option<&str> = None;
    let mut skeleton_arg: Option<&str> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--skeleton" => {
                i += 1;
                skeleton_arg = Some(args.get(i).map(String::as_str).ok_or("missing path/resref after --skeleton")?);
            }
            flag if flag.starts_with("--") => {
                return Err(
                    format!("unknown flag {flag}; usage: redemption-cli mdl check-pack <manifest.toml> [--skeleton <ref.mdl>]")
                        .into(),
                );
            }
            arg => {
                if manifest_arg.is_some() {
                    return Err(format!("unexpected extra argument {arg}").into());
                }
                manifest_arg = Some(arg);
            }
        }
        i += 1;
    }
    let manifest_arg = manifest_arg.ok_or("usage: redemption-cli mdl check-pack <manifest.toml> [--skeleton <ref.mdl>]")?;
    let manifest_path = Path::new(manifest_arg);

    // Only pin a single skeleton when --skeleton is explicitly given; otherwise each clip_pack
    // resolves its own reference skeleton from `pack.attach_before.first()`.
    let skeleton = match skeleton_arg {
        Some(s) => Some(load_optional_install(install, s)?),
        None => None,
    };

    let report = validate_anim_pack(manifest_path, install, skeleton.as_ref().map(|(m, _)| m))?;
    println!("check-pack: {}", manifest_path.display());
    println!(
        "  manifest_version={} clip_packs={} total_clips={} twoda_patches={} movesets={} models={}",
        report.manifest_version,
        report.packs_checked,
        report.total_clips,
        report.patches_checked,
        report.movesets_checked,
        report.models_checked,
    );
    if let Some((_, skel_label)) = &skeleton {
        println!("  reference skeleton override: {skel_label}");
    }
    for w in &report.warnings {
        println!("  WARN: {w}");
    }
    for e in &report.errors {
        println!("  ERR : {e}");
    }
    let verdict = if report.errors.is_empty() { "PASS" } else { "FAIL" };
    println!(
        "  RESULT: {verdict} (packs={}, clips={}, patches={}, movesets={}, models={}, errors={}, warnings={})",
        report.packs_checked,
        report.total_clips,
        report.patches_checked,
        report.movesets_checked,
        report.models_checked,
        report.errors.len(),
        report.warnings.len(),
    );

    if report.errors.is_empty() {
        Ok(())
    } else {
        Err(format!("check-pack failed with {} error(s)", report.errors.len()).into())
    }
}

/// Validates an [`AnimPackManifest`] (`redeemed_anim.toml`), every referenced `[[clip_pack]]`
/// MDL against its reference skeleton, every `[[twoda_patch]]`, every `[[moveset]]`, and every
/// `[models]` GLB override.
pub fn validate_anim_pack(
    manifest_path: &Path,
    install: Option<&Install>,
    skeleton: Option<&Model>,
) -> CliResult<PackCheckReport> {
    let manifest = AnimPackManifest::load(manifest_path)?;
    let mut report = PackCheckReport { manifest_version: manifest.version, ..Default::default() };
    let mut catalog = ClipMetadataCatalog::new();

    if manifest.clip_packs.is_empty() {
        report.warnings.push("manifest declares zero [[clip_pack]] entries".into());
    }

    for pack in &manifest.clip_packs {
        let resolved_mdl = resolve_pack_mdl(&manifest, pack, install);
        let (model, label) = match resolved_mdl {
            Ok(pair) => pair,
            Err(e) => {
                report.errors.push(format!("clip_pack {}: {e}", pack.id));
                continue;
            }
        };
        report.packs_checked += 1;
        report.total_clips += model.animations.len();
        catalog.ingest_model(&model);

        let per_pack_skeleton: Option<Model> = if skeleton.is_some() {
            None
        } else if let Some(inst) = install {
            let ref_name = pack.attach_before.first().map(String::as_str).unwrap_or("s_female02");
            load(inst, ref_name).ok().map(|(m, _)| m)
        } else {
            None
        };
        let effective_skeleton = skeleton.or(per_pack_skeleton.as_ref());

        let anim_report = validate_anim_model(&model, effective_skeleton);
        anim_report.print(&label, &model, effective_skeleton.map(|s| s.name.as_str()));
        for w in anim_report.warnings {
            report.warnings.push(format!("clip_pack {}: {w}", pack.id));
        }
        for e in anim_report.errors {
            report.errors.push(format!("clip_pack {}: {e}", pack.id));
        }
    }

    for patch_ref in &manifest.twoda_patches {
        let full = manifest.resolve_path(&patch_ref.file);
        let patch = match TwoDaPatch::load(&full) {
            Ok(p) => p,
            Err(e) => {
                report.errors.push(format!("twoda_patch {} ({}): {e}", patch_ref.table, full.display()));
                continue;
            }
        };
        if !patch.target.eq_ignore_ascii_case(&patch_ref.table) {
            report.warnings.push(format!(
                "twoda_patch {}: patch target {:?} differs from manifest table {:?}",
                full.display(),
                patch.target,
                patch_ref.table
            ));
        }
        // When a KOTOR II install is available, dry-run apply the delta patch in memory against
        // the real vanilla 2DA table to verify every column name & row range!
        if let Some(inst) = install {
            match load_install_2da(inst, &patch_ref.table) {
                Ok(Some(mut twoda)) => {
                    if let Err(e) = patch.apply_to_twoda(&mut twoda) {
                        report.errors.push(format!("twoda_patch {} apply failed: {e}", patch_ref.table));
                    }
                }
                Ok(None) => {
                    report.warnings.push(format!("twoda_patch {}: base table not found in install", patch_ref.table));
                }
                Err(e) => {
                    report.warnings.push(format!("twoda_patch {}: could not read base table ({e})", patch_ref.table));
                }
            }
        }
        report.patches_checked += 1;
    }

    for moveset_ref in &manifest.movesets {
        let full = manifest.resolve_path(&moveset_ref.file);
        let text = match fs::read_to_string(&full) {
            Ok(t) => t,
            Err(e) => {
                report.errors.push(format!("moveset {}: {e}", full.display()));
                continue;
            }
        };
        if let Err(e) = catalog.apply_moveset_toml(&text) {
            report.errors.push(format!("moveset {}: {e}", full.display()));
            continue;
        }
        report.movesets_checked += 1;
    }

    let mut models: Vec<(&String, &PathBuf)> = manifest.model_overrides.iter().collect();
    models.sort_by(|a, b| a.0.cmp(b.0));
    for (resref, rel_path) in models {
        let full = manifest.resolve_path(rel_path);
        match fs::File::open(&full) {
            Ok(mut f) => {
                use std::io::Read;
                let mut header = [0u8; 12];
                if f.read_exact(&mut header).is_err() {
                    report.errors.push(format!("models.{resref} ({}): truncated GLB (< 12 bytes)", full.display()));
                    continue;
                }
                let magic = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
                if magic != 0x4654_6C67 {
                    report.errors.push(format!(
                        "models.{resref} ({}): invalid glTF binary header magic {magic:#010x}",
                        full.display()
                    ));
                    continue;
                }
                report.models_checked += 1;
            }
            Err(e) => {
                report.errors.push(format!("models.{resref} ({}): {e}", full.display()));
            }
        }
    }

    Ok(report)
}

fn resolve_pack_mdl(
    manifest: &AnimPackManifest,
    pack: &tsl_anim::ClipPackEntry,
    install: Option<&Install>,
) -> CliResult<(Model, String)> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(file) = &pack.file {
        candidates.push(manifest.resolve_path(file));
    }
    candidates.push(manifest.resolve_path(Path::new(&format!("override/{}.mdl", pack.mdl))));
    candidates.push(manifest.resolve_path(Path::new(&format!("{}.mdl", pack.mdl))));

    for path in &candidates {
        if path.is_file() {
            let mdl = fs::read(path)?;
            let mdx = fs::read(path.with_extension("mdx")).unwrap_or_default();
            return Ok((Model::load(&mdl, &mdx)?, path.display().to_string()));
        }
    }
    if let Some(inst) = install {
        return load(inst, &pack.mdl);
    }
    Err(format!("could not locate {}.mdl (checked {:?})", pack.mdl, candidates).into())
}

fn load_install_2da(install: &Install, table: &str) -> CliResult<Option<TwoDA>> {
    let loose = tsl_formats::install::resolve_path_ci(&install.root, &format!("override/{table}.2da"));
    if loose.is_file() {
        return Ok(Some(TwoDA::parse(&fs::read(loose)?)?));
    }
    let Some(bytes) = install.bif_resource(table, restype("2da"))? else {
        return Ok(None);
    };
    Ok(Some(TwoDA::parse(&bytes)?))
}

fn load_optional_install(install: Option<&Install>, target: &str) -> CliResult<(Model, String)> {
    let path = Path::new(target);
    if path.is_file() {
        let mdl = fs::read(path)?;
        let mdx = fs::read(path.with_extension("mdx")).unwrap_or_default();
        return Ok((Model::load(&mdl, &mdx)?, path.display().to_string()));
    }
    let install = install.ok_or_else(|| format!("file not found: {target} (and no KOTOR II install available for resref lookup)"))?;
    load(install, target)
}

#[derive(Debug)]
pub struct ClipCheckSummary {
    pub name: String,
    pub length_s: f32,
    pub transition_s: f32,
    pub anim_nodes: usize,
    pub total_keys: usize,
    pub pos_nodes: Vec<String>,
    pub compressed_ori: usize,
    pub bad_norm: usize,
    pub sign_flips: usize,
    pub is_stance: bool,
    pub loop_pos_mm: f32,
    pub loop_rot_deg: f32,
    pub root_reach_xy_m: f32,
    pub root_peak_z_m: f32,
    pub events: Vec<(f32, String)>,
}

#[derive(Debug, Default)]
pub struct AnimCheckReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub skin_meshes: usize,
    pub max_skin_bones: usize,
    pub mixed_case_nodes: usize,
    pub has_humanoid_split: bool,
    pub clips: Vec<ClipCheckSummary>,
}

impl AnimCheckReport {
    fn print(&self, label: &str, model: &Model, skeleton_label: Option<&str>) {
        let game = match model.game {
            Game::Kotor1 => "KOTOR I",
            Game::Kotor2 => "KOTOR II",
        };
        println!("check-anim: {label}");
        println!(
            "  model={:?} supermodel={} game={game} class={:#x} anim_scale={:.3} nodes={} (mixed_case={}) anims={} skin_meshes={} (max_bones={}) humanoid_split={}",
            model.name,
            model.supermodel.as_deref().unwrap_or("none"),
            model.classification,
            model.animation_scale,
            model.nodes.len(),
            self.mixed_case_nodes,
            model.animations.len(),
            self.skin_meshes,
            self.max_skin_bones,
            self.has_humanoid_split,
        );
        if let Some(skel) = skeleton_label {
            println!("  reference skeleton: {skel}");
        }
        for c in &self.clips {
            let ev_str = if c.events.is_empty() {
                "(none)".to_string()
            } else {
                c.events.iter().map(|(t, n)| format!("{n}@{t:.3}s")).collect::<Vec<_>>().join(", ")
            };
            let loop_str = if c.is_stance {
                format!(" loop=({:.3}mm,{:.4}deg)", c.loop_pos_mm, c.loop_rot_deg)
            } else {
                String::new()
            };
            println!(
                "  [{:<14}] len={:.3}s trans={:.2}s nodes={:2} keys={:4} pos=[{}] ori_comp={} bad_norm={} flips={} root_xy={:.3}m peak_z={:.3}m{loop_str} ev=[{ev_str}]",
                c.name,
                c.length_s,
                c.transition_s,
                c.anim_nodes,
                c.total_keys,
                c.pos_nodes.join(","),
                c.compressed_ori,
                c.bad_norm,
                c.sign_flips,
                c.root_reach_xy_m,
                c.root_peak_z_m,
            );
        }
        for w in &self.warnings {
            println!("  WARN: {w}");
        }
        for e in &self.errors {
            println!("  ERR : {e}");
        }
        let verdict = if self.errors.is_empty() { "PASS" } else { "FAIL" };
        println!("  RESULT: {verdict} (clips={}, errors={}, warnings={})", self.clips.len(), self.errors.len(), self.warnings.len());
    }
}

/// Validates an animation/skeleton [`Model`] against Project Redemption's MDL authoring contract.
pub fn validate_anim_model(model: &Model, skeleton: Option<&Model>) -> AnimCheckReport {
    let mut report = AnimCheckReport::default();

    for problem in model.check() {
        report.errors.push(format!("model.check: {problem}"));
    }
    if model.game != Game::Kotor2 {
        report.warnings.push("model header uses KOTOR I function pointers".into());
    }
    if let Err(e) = validate_mdl_name(&model.name) {
        report.errors.push(format!("model.name: {e}"));
    }
    if let Some(supermodel) = &model.supermodel
        && !supermodel.is_empty()
        && !supermodel.eq_ignore_ascii_case("null")
        && let Err(e) = validate_mdl_name(supermodel)
    {
        report.errors.push(format!("model.supermodel: {e}"));
    }

    for (idx, node) in model.nodes.iter().enumerate() {
        if let Err(e) = validate_mdl_ascii_31(&node.name) {
            report.errors.push(format!("node#{idx}: {e}"));
        }
        if node.name.bytes().any(|b| b.is_ascii_uppercase()) {
            report.mixed_case_nodes += 1;
        }
        if let Some(mesh) = node.mesh()
            && let MeshKind::Skin(skin) = &mesh.kind
        {
            report.skin_meshes += 1;
            let bones = skin.bone_map.iter().filter(|&&b| b >= 0.0).count();
            report.max_skin_bones = report.max_skin_bones.max(bones);
            if bones > MAX_SKIN_BONES {
                report.errors.push(format!("skin mesh {}: {bones} bones exceeds max {MAX_SKIN_BONES}", node.name));
            }
        }
    }

    report.has_humanoid_split = BoneMask::has_humanoid_split(model);
    let expect_humanoid_topology = match skeleton {
        Some(ref_skel) => BoneMask::has_humanoid_split(ref_skel),
        None => model
            .supermodel
            .as_deref()
            .map(|s| {
                let low = s.to_ascii_lowercase();
                low.starts_with("s_female") || low.starts_with("s_male")
            })
            .unwrap_or(false),
    };
    if expect_humanoid_topology
        && let (Some(rd), Some(torso), Some(pelvis)) = (model.find("rootdummy"), model.find("torso_g"), model.find("pelvis_g"))
    {
        if model.nodes[torso].parent != Some(rd) {
            report.errors.push("skeleton topology: torso_g parent is not rootdummy".into());
        }
        if model.nodes[pelvis].parent != Some(rd) {
            report.errors.push("skeleton topology: pelvis_g parent is not rootdummy".into());
        }
    }

    let model_root_name = model.nodes.first().map(|n| n.name.as_str());

    for anim in &model.animations {
        if let Err(e) = validate_mdl_name(&anim.name) {
            report.errors.push(format!("anim({}): name: {e}", anim.name));
        }
        if let Err(e) = validate_mdl_name(&anim.root) {
            report.errors.push(format!("anim({}): root: {e}", anim.name));
        }
        if !anim.length.is_finite() || anim.length <= 0.0 {
            report.errors.push(format!("anim({}): non-positive or non-finite length {}", anim.name, anim.length));
        }

        let mut events_summary = Vec::with_capacity(anim.events.len());
        for ev in &anim.events {
            events_summary.push((ev.time, ev.name.clone()));
            if let Err(e) = validate_mdl_name(&ev.name) {
                report.errors.push(format!("anim({}): event {:?}: {e}", anim.name, ev.name));
            } else if let Err(e) = AnimEventToken::parse_strict(&ev.name) {
                report.errors.push(format!("anim({}): invalid event token {:?}: {e}", anim.name, ev.name));
            }
            if !ev.time.is_finite() || ev.time < -1e-4 || ev.time > anim.length + 1e-4 {
                report.errors.push(format!(
                    "anim({}): event {:?} at {:.4}s outside [0, {:.4}]",
                    anim.name, ev.name, ev.time, anim.length
                ));
            }
        }

        let is_stance = is_stance_loop_clip(&anim.name);
        let mut total_keys = 0usize;
        let mut pos_nodes: Vec<String> = Vec::new();
        let mut compressed_ori = 0usize;
        let mut bad_norm = 0usize;
        let mut sign_flips = 0usize;
        let mut loop_pos_mm = 0.0f32;
        let mut loop_rot_deg = 0.0f32;

        for anim_node in &anim.nodes {
            if let Err(e) = validate_mdl_ascii_31(&anim_node.name) {
                report.errors.push(format!("anim({}): node {:?}: {e}", anim.name, anim_node.name));
            }
            let is_root = anim_node.parent.is_none()
                || model_root_name.is_some_and(|r| r.eq_ignore_ascii_case(&anim_node.name));
            if is_root && !anim_node.controllers.is_empty() {
                report.errors.push(format!(
                    "anim({}): root node #0 ({}) has {} controller(s); root motion must live on rootdummy (#2)",
                    anim.name,
                    anim_node.name,
                    anim_node.controllers.len()
                ));
            }
            if let Some(ref_skel) = skeleton
                && !anim_node.controllers.is_empty()
                && ref_skel.find(&anim_node.name).is_none()
            {
                report.errors.push(format!(
                    "anim({}): animated node {:?} missing from reference skeleton {:?}",
                    anim.name, anim_node.name, ref_skel.name
                ));
            }

            let target_flags = model.find(&anim_node.name).map_or(anim_node.flags, |i| model.nodes[i].flags);
            for c in &anim_node.controllers {
                total_keys += c.keys();
                if let Some(&last_t) = c.times.last()
                    && last_t > anim.length + 1e-3
                {
                    report.errors.push(format!(
                        "anim({}): node {} controller {} last key {:.4}s exceeds length {:.4}s",
                        anim.name, anim_node.name, c.kind, last_t, anim.length
                    ));
                }
                for pair in c.times.windows(2) {
                    if !pair[0].is_finite() || !pair[1].is_finite() || pair[1] < pair[0] - 1e-5 {
                        report.errors.push(format!(
                            "anim({}): node {} controller {} has non-monotonic or non-finite key times",
                            anim.name, anim_node.name, c.kind
                        ));
                        break;
                    }
                }
                match c.kind {
                    Controller::POSITION => {
                        pos_nodes.push(anim_node.name.clone());
                        if !anim_node.name.eq_ignore_ascii_case("rootdummy") && !is_root {
                            report.warnings.push(format!(
                                "anim({}): position controller on non-rootdummy node {:?}",
                                anim.name, anim_node.name
                            ));
                        }
                        if is_stance && c.keys() >= 2 {
                            let p0 = c.key(0);
                            let pn = c.key(c.keys() - 1);
                            if p0.len() >= 3 && pn.len() >= 3 {
                                let dx = p0[0] - pn[0];
                                let dy = p0[1] - pn[1];
                                let dz = p0[2] - pn[2];
                                let mm = (dx * dx + dy * dy + dz * dz).sqrt() * 1000.0;
                                loop_pos_mm = loop_pos_mm.max(mm);
                            }
                        }
                    }
                    Controller::SCALE => {
                        if target_flags == NODE_HEADER {
                            report.errors.push(format!(
                                "anim({}): scale controller on dummy bone {:?}",
                                anim.name, anim_node.name
                            ));
                        }
                    }
                    Controller::ORIENTATION => {
                        if c.is_packed() {
                            compressed_ori += 1;
                            report.errors.push(format!(
                                "anim({}): node {} uses compressed quaternion track (columns=2); export with compress_quaternions=False",
                                anim.name, anim_node.name
                            ));
                        } else if (c.columns & 0xf) != 4 {
                            report.errors.push(format!(
                                "anim({}): node {} orientation has unexpected columns {:#x}",
                                anim.name, anim_node.name, c.columns
                            ));
                        }
                        let mut prev: Option<[f32; 4]> = None;
                        for k_idx in 0..c.keys() {
                            let k = c.key(k_idx);
                            if k.len() < 4 || !k[..4].iter().all(|v| v.is_finite()) {
                                bad_norm += 1;
                                continue;
                            }
                            let norm = (k[0] * k[0] + k[1] * k[1] + k[2] * k[2] + k[3] * k[3]).sqrt();
                            if (norm - 1.0).abs() > 2e-3 {
                                bad_norm += 1;
                            }
                            if let Some(p) = prev
                                && (p[0] * k[0] + p[1] * k[1] + p[2] * k[2] + p[3] * k[3]) < 0.0
                            {
                                sign_flips += 1;
                            }
                            prev = Some([k[0], k[1], k[2], k[3]]);
                        }
                        if is_stance && c.keys() >= 2 {
                            let k0 = c.key(0);
                            let kn = c.key(c.keys() - 1);
                            if k0.len() >= 4 && kn.len() >= 4 {
                                let ang = quat_angle_deg([k0[0], k0[1], k0[2], k0[3]], [kn[0], kn[1], kn[2], kn[3]]);
                                loop_rot_deg = loop_rot_deg.max(ang);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        if bad_norm > 0 {
            report.errors.push(format!("anim({}): {bad_norm} non-unit or non-finite quaternion key(s)", anim.name));
        }
        if sign_flips > 0 {
            report.warnings.push(format!("anim({}): {sign_flips} quaternion sign flip(s)", anim.name));
        }
        if is_stance && (loop_pos_mm > MAX_LOOP_POS_MM || loop_rot_deg > MAX_LOOP_ROT_DEG) {
            report.errors.push(format!(
                "anim({}): stance loop seam error pos={loop_pos_mm:.3}mm (max {MAX_LOOP_POS_MM}) rot={loop_rot_deg:.4}deg (max {MAX_LOOP_ROT_DEG})",
                anim.name
            ));
        }

        let (root_reach_xy_m, root_peak_z_m) = match RootMotionCurve::extract(anim) {
            Some(curve) => (curve.max_xy_reach, curve.peak_z),
            None => (0.0, 0.0),
        };

        report.clips.push(ClipCheckSummary {
            name: anim.name.clone(),
            length_s: anim.length,
            transition_s: anim.transition,
            anim_nodes: anim.nodes.len(),
            total_keys,
            pos_nodes,
            compressed_ori,
            bad_norm,
            sign_flips,
            is_stance,
            loop_pos_mm,
            loop_rot_deg,
            root_reach_xy_m,
            root_peak_z_m,
            events: events_summary,
        });
    }

    report
}

fn quat_angle_deg(a: [f32; 4], b: [f32; 4]) -> f32 {
    let norm = |q: [f32; 4]| {
        let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
        if len > 0.0 { [q[0] / len, q[1] / len, q[2] / len, q[3] / len] } else { [0.0, 0.0, 0.0, 1.0] }
    };
    let a = norm(a);
    let mut b = norm(b);
    if a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3] < 0.0 {
        b = [-b[0], -b[1], -b[2], -b[3]];
    }
    let d = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2) + (a[3] - b[3]).powi(2)).sqrt();
    (2.0 * (d * 0.5).clamp(0.0, 1.0).asin()).to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_formats::mdl::{Animation, Event, NODE_MESH, NODE_SKIN, Skin, VertexData, VertexLayout};

    fn dummy(name: &str, idx: u16, parent: Option<usize>) -> Node {
        Node {
            flags: NODE_HEADER,
            supernode: idx,
            name_index: idx,
            name: name.into(),
            parent,
            children: Vec::new(),
            position: [0.0; 3],
            orientation: [1.0, 0.0, 0.0, 0.0],
            controllers: Vec::new(),
            part: Part::None,
        }
    }

    fn base_model() -> Model {
        let mut nodes = vec![
            dummy("s_redeemed_combat", 0, None),
            dummy("cutscenedummy", 1, Some(0)),
            dummy("rootdummy", 2, Some(1)),
            dummy("torso_g", 3, Some(2)),
            dummy("pelvis_g", 4, Some(2)),
        ];
        nodes[0].children.push(1);
        nodes[1].children.push(2);
        nodes[2].children.extend([3, 4]);
        Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_redeemed_combat".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: nodes.len() as u32,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: Some("s_female02".into()),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: nodes.iter().map(|n| n.name.clone()).collect(),
            nodes,
            animations: Vec::new(),
        }
    }

    fn valid_stance_anim() -> Animation {
        let mut rd = dummy("rootdummy", 2, Some(1));
        rd.controllers.push(Controller {
            kind: Controller::POSITION,
            target: 0x10,
            columns: 3,
            times: vec![0.0, 0.5, 1.0],
            values: vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.02, 0.0, 0.0, 0.0],
            packed_words: Vec::new(),
        });
        let mut torso = dummy("torso_g", 3, Some(2));
        torso.controllers.push(Controller {
            kind: Controller::ORIENTATION,
            target: 0x1c,
            columns: 4,
            times: vec![0.0, 1.0],
            values: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            packed_words: Vec::new(),
        });
        Animation {
            function_pointers: Game::KOTOR2_ANIMATION,
            name: "g2r2".into(),
            length: 1.0,
            transition: 0.25,
            root: "s_redeemed_combat".into(),
            node_count: 5,
            events: vec![Event { time: 0.25, name: "cc:combo".into() }, Event { time: 0.5, name: "hit:1".into() }],
            nodes: vec![dummy("s_redeemed_combat", 0, None), rd, torso],
        }
    }

    #[test]
    fn valid_anim_model_passes_with_zero_errors() {
        let mut m = base_model();
        m.animations.push(valid_stance_anim());
        let rep = validate_anim_model(&m, Some(&base_model()));
        assert!(rep.errors.is_empty(), "unexpected errors: {:?}", rep.errors);
        assert!(rep.warnings.is_empty(), "unexpected warnings: {:?}", rep.warnings);
        assert!(rep.has_humanoid_split);
    }

    #[test]
    fn catches_name_quat_root_scale_event_loop_and_skin_bone_violations() {
        let mut m = base_model();
        // > 31 byte model name & uppercase supermodel.
        m.name = "a".repeat(32);
        m.supermodel = Some("S_Female02".into());
        // Skin mesh with 25 bones (> 24 limit).
        let mut skin_node = dummy("badskin", 5, Some(0));
        skin_node.flags = NODE_HEADER | NODE_MESH | NODE_SKIN;
        skin_node.part = Part::Mesh(Box::new(Mesh {
            function_pointers: [0, 0],
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            average: [0.0; 3],
            diffuse: [1.0; 3],
            ambient: [1.0; 3],
            transparency_hint: 0,
            textures: [String::new(), String::new()],
            texture_count: 0,
            animate_uv: false,
            uv_direction: [0.0; 2],
            uv_jitter: 0.0,
            uv_jitter_speed: 0.0,
            render: true,
            shadow: false,
            beaming: false,
            background_geometry: false,
            rotate_texture: false,
            lightmapped: false,
            dirt_enabled: false,
            dirt_texture: 0,
            dirt_coordinate_space: 0,
            hide_in_holograms: false,
            total_area: 0.0,
            mdx_offset: 0,
            layout: VertexLayout::default(),
            vertices: Vec::new(),
            faces: Vec::new(),
            index_lists: Vec::new(),
            vertex_data: VertexData::default(),
            kind: MeshKind::Skin(Skin {
                weights_offset: None,
                indices_offset: None,
                bone_map: vec![0.0; 25],
                qbones: Vec::new(),
                tbones: Vec::new(),
                bone_constants: Vec::new(),
                bones: [0; 16],
            }),
        }));
        m.nodes.push(skin_node);

        // Animation violating root #0 controller, dummy scale, packed quat, bad norm, bad event, broken stance seam.
        let mut anim = valid_stance_anim();
        anim.events.push(Event { time: 0.3, name: "bogus_event".into() });
        anim.nodes[0].controllers.push(Controller {
            kind: Controller::POSITION,
            target: 0x10,
            columns: 3,
            times: vec![0.0],
            values: vec![0.0, 0.1, 0.0],
            packed_words: Vec::new(),
        });
        anim.nodes[2].controllers.push(Controller {
            kind: Controller::SCALE,
            target: 0xffff,
            columns: 1,
            times: vec![0.0],
            values: vec![1.0],
            packed_words: Vec::new(),
        });
        // Packed orientation (columns=2) + non-unit quaternion + broken loop seam (45 deg at end).
        let half = std::f32::consts::FRAC_1_SQRT_2;
        anim.nodes[2].controllers[0] = Controller {
            kind: Controller::ORIENTATION,
            target: 0x1c,
            columns: 2,
            times: vec![0.0, 1.0],
            values: vec![0.0, 0.0, 0.0, 2.0, 0.0, 0.0, half, half],
            packed_words: vec![0, 0],
        };
        m.animations.push(anim);

        let rep = validate_anim_model(&m, None);
        let joined = rep.errors.join("\n");
        assert!(joined.contains("32 bytes"), "missing >31 byte error: {joined}");
        assert!(joined.contains("not lowercase"), "missing uppercase error: {joined}");
        assert!(joined.contains("25 bones exceeds max 24"), "missing >24 skin bones error: {joined}");
        assert!(joined.contains("root node #0"), "missing root #0 controller error: {joined}");
        assert!(joined.contains("scale controller on dummy bone"), "missing dummy scale error: {joined}");
        assert!(joined.contains("compressed quaternion track"), "missing compressed quat error: {joined}");
        assert!(joined.contains("non-unit"), "missing unit norm error: {joined}");
        assert!(joined.contains("invalid event token"), "missing invalid event error: {joined}");
        assert!(joined.contains("stance loop seam error"), "missing loop seam error: {joined}");
    }

    #[test]
    fn check_pack_validates_manifest_mdl_twoda_patch_and_moveset() {
        let dir = std::env::temp_dir().join(format!("tsl_check_pack_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("patches")).unwrap();
        fs::create_dir_all(dir.join("movesets")).unwrap();

        let mut model = base_model();
        model.animations.push(valid_stance_anim());
        let (mdl_bytes, mdx_bytes) = model.write().expect("write synthetic pack mdl");
        fs::write(dir.join("s_redeemed_combat.mdl"), mdl_bytes).unwrap();
        fs::write(dir.join("s_redeemed_combat.mdx"), mdx_bytes).unwrap();

        fs::write(
            dir.join("patches/animations.patch.toml"),
            r#"
target = "animations"
[[upsert_row]]
row = 1800
label = "1800"
cells = { name = "g2r2" }
"#,
        )
        .unwrap();

        fs::write(
            dir.join("movesets/test.toml"),
            r#"
[clip."g2r2"]
tempo = 1.0
buffer_crossfade_s = 0.040
recovery_crossfade_s = 0.150
priority = { priority = 50, overridden_by = 1000, type_id = 0x0400, blocked_by = 0x6000 }

[form.makashi]
spell_id = 0x103
stance_1h = ["g2r2", "g2r1"]
combo_light = ["g2r2"]
"#,
        )
        .unwrap();

        let manifest_path = dir.join("redeemed_anim.toml");
        fs::write(
            &manifest_path,
            r#"
version = 1

[[clip_pack]]
id = "test_pack"
mdl = "s_redeemed_combat"
file = "s_redeemed_combat.mdl"
attach_before = ["s_female02"]
priority = 100

[[twoda_patch]]
table = "animations"
file = "patches/animations.patch.toml"

[[moveset]]
file = "movesets/test.toml"
"#,
        )
        .unwrap();

        let skeleton = base_model();
        let rep = validate_anim_pack(&manifest_path, None, Some(&skeleton)).expect("validate_anim_pack");
        assert!(rep.errors.is_empty(), "unexpected errors: {:?}", rep.errors);
        assert!(rep.warnings.is_empty(), "unexpected warnings: {:?}", rep.warnings);
        assert_eq!(rep.packs_checked, 1);
        assert_eq!(rep.total_clips, 1);
        assert_eq!(rep.patches_checked, 1);
        assert_eq!(rep.movesets_checked, 1);

        // Now add [models] entries (one valid GLB magic, one invalid/missing) and verify validation.
        fs::create_dir_all(dir.join("models")).unwrap();
        let mut glb = Vec::new();
        glb.extend_from_slice(&0x4654_6C67u32.to_le_bytes()); // "glTF"
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&12u32.to_le_bytes());
        fs::write(dir.join("models/good.glb"), &glb).unwrap();
        fs::write(dir.join("models/bad.glb"), b"NOT_A_GLTF_HEADER").unwrap();
        fs::write(
            &manifest_path,
            r#"
version = 1

[[clip_pack]]
id = "test_pack"
mdl = "s_redeemed_combat"
file = "s_redeemed_combat.mdl"
attach_before = ["s_female02"]
priority = 100

[models]
good_prop = "models/good.glb"
bad_prop = "models/bad.glb"
missing_prop = "models/missing.glb"
"#,
        )
        .unwrap();
        let rep2 = validate_anim_pack(&manifest_path, None, Some(&skeleton)).expect("validate_anim_pack");
        assert_eq!(rep2.models_checked, 1);
        let errs = rep2.errors.join("\n");
        assert!(errs.contains("models.bad_prop"), "{errs}");
        assert!(errs.contains("models.missing_prop"), "{errs}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_obj_tracks_v_vt_vn_counters_independently() {
        use tsl_formats::mdl::Face;
        let make_mesh = |has_uv: bool, has_vn: bool| -> Mesh {
            let mut vd = VertexData::default();
            if has_uv {
                vd.uvs[0] = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
            }
            if has_vn {
                vd.normals = vec![[0.0, 0.0, 1.0]; 3];
            }
            Mesh {
                function_pointers: [0, 0],
                bounding_box: [[0.0; 3]; 2],
                radius: 1.0,
                average: [0.0; 3],
                diffuse: [1.0; 3],
                ambient: [1.0; 3],
                transparency_hint: 0,
                textures: [String::new(), String::new()],
                texture_count: 0,
                animate_uv: false,
                uv_direction: [0.0; 2],
                uv_jitter: 0.0,
                uv_jitter_speed: 0.0,
                render: true,
                shadow: false,
                beaming: false,
                background_geometry: false,
                rotate_texture: false,
                lightmapped: false,
                dirt_enabled: false,
                dirt_texture: 0,
                dirt_coordinate_space: 0,
                hide_in_holograms: false,
                total_area: 0.5,
                mdx_offset: 0,
                layout: VertexLayout::default(),
                vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                faces: vec![Face {
                    normal: [0.0, 0.0, 1.0],
                    distance: 0.0,
                    material: 0,
                    adjacent: [0xffff; 3],
                    vertices: [0, 1, 2],
                }],
                index_lists: vec![vec![0, 1, 2]],
                vertex_data: vd,
                kind: MeshKind::TriMesh,
            }
        };
        let mut m = base_model();
        let mut plain = dummy("plain_mesh", 5, Some(0));
        plain.flags = NODE_HEADER | NODE_MESH;
        plain.part = Part::Mesh(Box::new(make_mesh(false, false)));
        let mut textured = dummy("tex_mesh", 6, Some(0));
        textured.flags = NODE_HEADER | NODE_MESH;
        textured.part = Part::Mesh(Box::new(make_mesh(true, true)));
        m.nodes.push(plain);
        m.nodes.push(textured);

        let out = std::env::temp_dir().join(format!("pr_obj_test_{}.obj", std::process::id()));
        let (verts, faces) = write_obj(&m, &out).unwrap();
        assert_eq!((verts, faces), (6, 2));
        let text = fs::read_to_string(&out).unwrap();
        // First mesh has v 1..3 (no vt, no vn): `f 1 2 3`.
        assert!(text.contains("f 1 2 3\n"), "{text}");
        // Second mesh has v 4..6, vt 1..3, vn 1..3: `f 4/1/1 5/2/2 6/3/3` (NOT 4/4/4!).
        assert!(text.contains("f 4/1/1 5/2/2 6/3/3\n"), "{text}");
        let _ = fs::remove_file(&out);
    }
}
