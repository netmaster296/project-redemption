//! `tsl wok`: walkmesh summaries, and the engine's walkmesh queries on a module's area.
//!
//! Resources are found the way the game finds them while a module is loaded: override/
//! first, then the module (its .mod, or else its .rim and _s.rim), then chitin.key.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::path::Path;
use std::time::Instant;

use tsl_formats::bwm::Walkmesh;
use tsl_formats::gff::{Gff, Value};
use tsl_formats::lyt::Layout;
use tsl_formats::twoda::TwoDA;
use tsl_formats::{Install, ResType};
use tsl_resman::{Kind, ResMan};
use tsl_walkmesh::{Area, SurfaceMaterials, Vec3};

type CliResult<T = ()> = Result<T, Box<dyn Error>>;

/// The creature `wok line` and `wok check` test walks for, unless given: about human-sized.
/// (The engine passes the walking creature's own radius and height.)
const DEFAULT_RADIUS: f32 = 0.3;
const DEFAULT_HEIGHT: f32 = 2.0;

pub fn run(install: &Install, args: &[String]) -> CliResult {
    let arg = |i: usize| args.get(i).map(String::as_str);
    let number = |i: usize| -> CliResult<f32> { Ok(arg(i).ok_or(crate::USAGE)?.parse()?) };
    match arg(0) {
        Some("height") => {
            let module = arg(1).ok_or(crate::USAGE)?;
            let point = [number(2)?, number(3)?, if arg(4).is_some() { number(4)? } else { 0.0 }];
            height(install, module, point)
        }
        Some("line") => {
            let module = arg(1).ok_or(crate::USAGE)?;
            let start = [number(2)?, number(3)?, number(4)?];
            let end = [number(5)?, number(6)?, number(7)?];
            let radius = if arg(8).is_some() { number(8)? } else { DEFAULT_RADIUS };
            let height = if arg(9).is_some() { number(9)? } else { DEFAULT_HEIGHT };
            line(install, module, start, end, radius, height)
        }
        Some("check") => check(install),
        Some(target) => summary(install, target),
        None => Err(crate::USAGE.into()),
    }
}

/// A resource manager set up as the game's is with `module` loaded (or none).
fn resources(install: &Install, module: Option<&str>) -> CliResult<ResMan> {
    let mut resman = ResMan::new(&install.root);
    resman.add("HD0:CHITIN", Kind::KeyFile, 0)?;
    resman.add("OVERRIDE:", Kind::Directory, 0)?;
    if let Some(module) = module {
        let mod_name = format!("MODULES:{module}");
        if resman
            .file_for(&mod_name, Kind::Encapsulated)
            .is_some_and(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mod")))
        {
            resman.add(&mod_name, Kind::Encapsulated, 2)?;
        } else if resman.file_for(&mod_name, Kind::Image).is_some() {
            resman.add(&mod_name, Kind::Image, 0)?;
            resman.add(&format!("MODULES:{module}_s"), Kind::Image, 0)?;
        } else {
            let folder = tsl_formats::install::resolve_path_ci(&install.root, "modules");
            return Err(format!("no module {module} (.mod or .rim) in {}", folder.display()).into());
        }
    }
    Ok(resman)
}

/// The type of one of the extensions this module names.
fn restype(ext: &str) -> ResType {
    ResType::from_extension(ext).expect("an extension in ResType's table")
}

fn surface_materials(resman: &ResMan) -> CliResult<(SurfaceMaterials, TwoDA)> {
    let data = resman.read("surfacemat", restype("2da"))?.ok_or("no surfacemat.2da")?;
    let table = TwoDA::parse(&data)?;
    Ok((SurfaceMaterials::from_2da(&table), table))
}

/// The area module.ifo enters (Mod_Entry_Area), whose layout and walkmeshes have its name.
/// Most KOTOR II modules' areas have the module's name, but 15 reuse another module's area
/// (004ebo..012ebo enter 003ebo, 907mal enters 904mal), and KOTOR I's mostly don't (module
/// danm13's area is m13aa). The module name if there is no module.ifo.
fn area_name(resman: &ResMan, module: &str) -> CliResult<String> {
    let Some(ifo) = resman.read("module", restype("ifo"))? else { return Ok(module.to_string()) };
    match Gff::parse(&ifo)?.root.get("Mod_Entry_Area") {
        Some(Value::ResRef(area)) => Ok(area.as_str().to_ascii_lowercase()),
        _ => Err(format!("{module}: module.ifo has no Mod_Entry_Area").into()),
    }
}

/// The area of `module`.
fn load_area(resman: &ResMan, module: &str) -> CliResult<(Area, TwoDA)> {
    let name = area_name(resman, module)?;
    let layout = resman.read(&name, restype("lyt"))?.ok_or_else(|| format!("no {name}.lyt"))?;
    let layout = Layout::parse(&layout)?;
    let (materials, table) = surface_materials(resman)?;
    let area = Area::new(&layout, materials, |room| {
        resman.read(room.as_str(), restype("wok"))?.map(|data| Walkmesh::parse(&data)).transpose()
    })?;
    Ok((area, table))
}

fn material_name(table: &TwoDA, material: u32) -> String {
    let label = table.get(material as usize, "label").unwrap_or("?");
    format!("{material} {label}")
}

fn show(v: Vec3) -> String {
    format!("({:.3}, {:.3}, {:.3})", v[0], v[1], v[2])
}

fn summary(install: &Install, target: &str) -> CliResult {
    let resman = resources(install, None)?;
    let (data, name) = if Path::new(target).is_file() {
        (fs::read(target)?, target.to_string())
    } else {
        let (name, ext) = target.rsplit_once('.').unwrap_or((target, "wok"));
        let restype = ResType::from_extension(ext).ok_or_else(|| format!("unknown resource type .{ext}"))?;
        let data = resman.read(name, restype)?.ok_or_else(|| format!("{name}.{ext} not in override/ or the BIFs"))?;
        (data, format!("{name}.{ext}"))
    };
    let mesh = Walkmesh::parse(&data)?;
    let (_, table) = surface_materials(&resman)?;
    let kind = if mesh.in_world_space() { "area room, area coordinates" } else { "placeable or door, object coordinates" };
    println!("{name}: {kind} (type {})", mesh.mesh_type);
    println!("  {} vertices, {} faces, {} walkable", mesh.vertices.len(), mesh.faces.len(), mesh.walkable_faces());
    if let Some((lo, hi)) = mesh.bounds() {
        println!("  bounds {} to {}", show(lo), show(hi));
    }
    let mut materials: BTreeMap<u32, usize> = BTreeMap::new();
    for &m in &mesh.materials {
        *materials.entry(m).or_default() += 1;
    }
    let listed: Vec<String> = materials.iter().map(|(&m, n)| format!("{} x{n}", material_name(&table, m))).collect();
    if !listed.is_empty() {
        println!("  materials: {}", listed.join(", "));
    }
    if mesh.in_world_space() {
        let rooms: BTreeSet<i32> = mesh.edges.iter().map(|e| e.transition).filter(|&t| t >= 0).collect();
        println!(
            "  {} AABB nodes, {} perimeter edges in {} loops, leading to rooms {rooms:?}",
            mesh.aabbs.len(),
            mesh.edges.len(),
            mesh.perimeters.len()
        );
    } else {
        println!("  use points {} and {}, offset {}", show(mesh.use_positions[0]), show(mesh.use_positions[1]), show(mesh.position));
    }
    Ok(())
}

fn height(install: &Install, module: &str, point: Vec3) -> CliResult {
    let resman = resources(install, Some(module))?;
    let (area, table) = load_area(&resman, module)?;
    let with_mesh = area.rooms.iter().filter(|r| r.walkmesh.is_some()).count();
    println!("{module}: {} rooms, {with_mesh} with walkmeshes", area.rooms.len());
    let found = area.room_at(point, None)?;
    let Some(room) = found.room else {
        println!("{}: over no room's walkmesh (within 1000 above or below)", show(point));
        return Ok(());
    };
    let face = found.face;
    let mesh = area.room_mesh(room).ok_or("room without a mesh")?;
    let material = mesh.mesh.material(face as usize)?;
    let (height, _) = area.compute_height(point, true, None)?;
    let (any_height, _) = area.compute_height(point, false, None)?;
    println!("{}: room {} (#{room}), face {face}, material {}", show(point), area.rooms[room].model, material_name(&table, material));
    println!("  height {height:.4} (that face's plane)");
    if any_height != height {
        println!("  height {any_height:.4} (topmost face of any material from z 1000 down, as ComputeHeight without the found face)");
    }
    println!("  position walkable: {}", area.position_walkable(point)?);
    Ok(())
}

fn line(install: &Install, module: &str, start: Vec3, end: Vec3, radius: f32, height: f32) -> CliResult {
    let resman = resources(install, Some(module))?;
    let (area, _) = load_area(&resman, module)?;
    let verdict = area.test_direct_line(start, end, radius, height)?;
    println!(
        "direct line {} to {} (radius {radius}, height {height}): {verdict:?} ({})",
        show(start),
        show(end),
        verdict.engine_code()
    );
    match area.clear_line_of_sight(start, end)? {
        Ok(()) => println!("line of sight: clear"),
        Err(at) => println!("line of sight: blocked at {}", show(at)),
    }
    Ok(())
}

/// Every area in the install, built from its layout as the engine builds it, with the
/// queries run on each room's walkable faces to check them against the data.
fn check(install: &Install) -> CliResult {
    let start = Instant::now();
    let modules: BTreeSet<String> = install
        .archive_paths()?
        .iter()
        .filter(|p| p.parent().and_then(|d| d.file_name()).is_some_and(|d| d.eq_ignore_ascii_case("modules")))
        .filter_map(|p| p.file_stem()?.to_str().map(str::to_ascii_lowercase))
        .filter(|stem| !stem.ends_with("_s") && !stem.ends_with("_dlg"))
        .collect();
    let mut stats = Stats::default();
    for module in &modules {
        let resman = resources(install, Some(module))?;
        if resman.locate(&area_name(&resman, module)?, restype("lyt")).is_none() {
            stats.without_layout.push(module.clone());
            continue;
        }
        let (area, _) = load_area(&resman, module)?;
        stats.area(module, &area);
    }
    stats.report(start);
    Ok(())
}

#[derive(Default)]
struct Stats {
    areas: usize,
    rooms: usize,
    placeholders: usize,
    missing: Vec<String>,
    without_layout: Vec<String>,
    /// Walkmeshes whose walkable faces (by surfacemat's Walk) are not exactly the first ones.
    unsorted: Vec<String>,
    /// Perimeter edges naming a room past the layout's end.
    bad_transitions: Vec<String>,
    /// Rooms whose layout position is inside their walkmesh's x-y bounds, and ones whose
    /// bounds hold (0, 0) instead.
    position_inside: usize,
    origin_inside: usize,
    /// Walkable-face centres: how many GetRoom/ComputeHeight put on their own face, on
    /// another face at the same height, or elsewhere.
    centres: usize,
    own_face: usize,
    same_height: usize,
    elsewhere: usize,
    elsewhere_examples: Vec<String>,
    /// Direct lines between the centres of neighbouring walkable faces, by verdict, for a
    /// creature of no size.
    lines: BTreeMap<String, usize>,
    line_examples: Vec<String>,
    sight_blocked: usize,
    /// Perimeter edges leading to another room: how many have a matching edge leading back
    /// in that room's walkmesh as stored, and how many would after moving each walkmesh by
    /// its layout position.
    transition_edges: usize,
    matched_as_stored: usize,
    matched_when_moved: usize,
}

/// Each perimeter edge's midpoint and the room it leads to.
fn transition_midpoints(mesh: &Walkmesh) -> Vec<(Vec3, i32)> {
    let mut out = Vec::new();
    let mut start = 0;
    for &end in &mesh.perimeters {
        let end = end as usize;
        for e in start..end {
            let next = if e + 1 == end { start } else { e + 1 };
            let (a, b) = (mesh.edge_start(e), mesh.edge_start(next));
            out.push((std::array::from_fn(|i| (a[i] + b[i]) / 2.0), mesh.edges[e].transition));
        }
        start = end;
    }
    out
}

impl Stats {
    fn area(&mut self, module: &str, area: &Area) {
        self.areas += 1;
        let walk = |m: u32| area.materials.walk(m) != 0;
        for (index, room) in area.rooms.iter().enumerate() {
            self.rooms += 1;
            if room.is_placeholder() {
                self.placeholders += 1;
                continue;
            }
            let Some(m) = &room.walkmesh else {
                self.missing.push(format!("{module}/{}", room.model));
                continue;
            };
            let name = format!("{module}/{}.wok", room.model);
            let walkable = m.walkable_faces();
            if m.materials.iter().enumerate().any(|(f, &mat)| walk(mat) != (f < walkable)) {
                self.unsorted.push(name.clone());
            }
            if m.edges.iter().any(|e| e.transition >= area.rooms.len() as i32) {
                self.bad_transitions.push(name.clone());
            }
            if let Some((lo, hi)) = m.bounds() {
                let inside = |p: [f32; 2]| (0..2).all(|i| lo[i] <= p[i] && p[i] <= hi[i]);
                self.position_inside += usize::from(inside([room.position[0], room.position[1]]));
                self.origin_inside += usize::from(inside([0.0, 0.0]));
            }

            let centre = |face: usize| -> Vec3 {
                let t = m.triangle(face);
                std::array::from_fn(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0)
            };
            for (mid, other) in transition_midpoints(m) {
                let Some(beyond) = usize::try_from(other).ok().and_then(|o| area.rooms.get(o)) else { continue };
                let Some(beyond_mesh) = &beyond.walkmesh else { continue };
                if other as usize == index {
                    continue;
                }
                self.transition_edges += 1;
                let back = transition_midpoints(beyond_mesh);
                let near = |a: Vec3, b: Vec3| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-3);
                let moved = |p: Vec3, by: Vec3| -> Vec3 { std::array::from_fn(|i| p[i] + by[i]) };
                let leads_back = |&&(_, t): &&(Vec3, i32)| t == index as i32;
                self.matched_as_stored += usize::from(back.iter().filter(leads_back).any(|&(b, _)| near(mid, b)));
                self.matched_when_moved += usize::from(
                    back.iter().filter(leads_back).any(|&(b, _)| near(moved(mid, room.position), moved(b, beyond.position))),
                );
            }

            for face in 0..walkable {
                let c = centre(face);
                self.centres += 1;
                let found = area.room_at(c, Some(index as i32)).map(|f| (f.room, f.face));
                let height = area.compute_height(c, true, Some(index as i32)).map_or(f32::NAN, |(h, _)| h);
                if found == Ok((Some(index), face as i32)) {
                    self.own_face += 1;
                } else if (height - c[2]).abs() < 0.01 {
                    self.same_height += 1;
                } else {
                    self.elsewhere += 1;
                    if self.elsewhere_examples.len() < 5 {
                        self.elsewhere_examples.push(format!("{name} face {face} centre {c:?}: {found:?} at height {height}"));
                    }
                }
                for neighbour in m.adjacency[face].iter().filter_map(|&side| usize::try_from(side).ok().map(|s| s / 3)) {
                    let verdict = area.test_direct_line(c, centre(neighbour), 0.0, DEFAULT_HEIGHT);
                    let clear = verdict == Ok(tsl_walkmesh::DirectLine::Clear);
                    let count = self.lines.entry(format!("{verdict:?}")).or_default();
                    *count += 1;
                    if !clear && self.line_examples.len() < 5 {
                        self.line_examples.push(format!("{name} face {face} to {neighbour}: {verdict:?} {:?} {:?}", c, centre(neighbour)));
                    }
                }
                let above = [c[0], c[1], c[2] + 1.0];
                if !matches!(area.clear_line_of_sight(above, [c[0], c[1], c[2] - 1.0]), Ok(Ok(()))) {
                    self.sight_blocked += 1;
                }
            }
        }
    }

    fn report(&self, start: Instant) {
        let with_mesh = self.rooms - self.placeholders - self.missing.len();
        println!("{} areas built in {:.1}s: {} rooms, {with_mesh} with walkmeshes, {} placeholders, {} without a .wok", self.areas, start.elapsed().as_secs_f64(), self.rooms, self.placeholders, self.missing.len());
        let list = |items: &[String]| items.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
        if !self.missing.is_empty() {
            println!("  rooms without a .wok: {}", list(&self.missing));
        }
        if !self.without_layout.is_empty() {
            println!("  modules without a layout: {}", list(&self.without_layout));
        }
        println!("  walkable faces first (by surfacemat Walk): {} of {with_mesh} walkmeshes; exceptions: {}", with_mesh - self.unsorted.len(), list(&self.unsorted));
        println!("  transitions within the layout: {} of {with_mesh}; exceptions: {}", with_mesh - self.bad_transitions.len(), list(&self.bad_transitions));
        println!("  layout position inside the walkmesh's x-y bounds: {} rooms; (0, 0) inside instead: {}", self.position_inside, self.origin_inside);
        println!(
            "  edges leading to another room: {}; matching an edge leading back as stored: {}; after moving rooms by their layout positions: {}",
            self.transition_edges, self.matched_as_stored, self.matched_when_moved
        );
        println!(
            "  walkable-face centres: {} on their own face, {} on another face at the same height, {} elsewhere (of {})",
            self.own_face, self.same_height, self.elsewhere, self.centres
        );
        for example in &self.elsewhere_examples {
            println!("      {example}");
        }
        let lines: Vec<String> = self.lines.iter().map(|(v, n)| format!("{v} {n}")).collect();
        println!("  direct lines between neighbouring walkable-face centres (radius 0): {}", lines.join(", "));
        for example in &self.line_examples {
            println!("      {example}");
        }
        println!("  vertical sight lines through face centres blocked by the floor: {} of {}", self.sight_blocked, self.centres);
    }
}
