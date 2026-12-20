//! Path requests off the game, over installed modules: each module's area loaded by tsl-world
//! and placed by tsl-sim (creatures, doors, placeables where the GIT puts them), its.pth
//! loaded as LoadPathPoints does, and requests between walkable points planned step by step by
//! the server's pathfinder with the deterministic clock. Every path found must be walkable:
//! TestDirectLine between consecutive waypoints (as the walker, among the area's doors
//! placeables and creatures) meets no wall, door or placeable and stays on the walkmesh; a
//! creature in the way is allowed (creatures move, and the path-point search goes round them by
//! cost only). The same requests through the game's own with the same clock are
//! walkmesh-reference's (path_check.rs, `--paths`). Without the install it passes without
//! checking anything.

use std::path::Path;

use tsl_formats::ResType;
use tsl_formats::bwm::Walkmesh;
use tsl_formats::lyt::Layout;
use tsl_formats::twoda::TwoDA;
use tsl_resman::{Kind as Source, ResMan};
use tsl_sim::path::{PathPoints, PathRequest, Paths, STEP_BUDGET};
use tsl_walkmesh::pathfind::Outcome;
use tsl_sim::Thing;
use tsl_walkmesh::{DirectLine, StaticBox, Statics, SurfaceMaterials, Vec3, WalkHitInfo, Walker, WalkerObjects};
use tsl_world::git::restype;
use tsl_world::gff::{File, Reader};
use tsl_world::talk::TalkTable;
use tsl_world::{Area, ObjectId, ObjectIds, TableSet};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };
/// Areas across the game (SIM_PATH_MODULES=all, or a comma-separated list, for others).
const MODULES: [&str; 8] = ["001ebo", "101per", "203tel", "262tel", "301nar", "401dxn", "601dan", "702kor"];
/// The area's id (any id no object has).
const AREA_ID: u32 = 0x7e00_0042;

fn ext(e: &str) -> ResType {
    ResType::from_extension(e).expect("known extension")
}

/// The game's sources with `module` loaded.
fn resources(root: &Path, module: &str) -> ResMan {
    let mut res = ResMan::new(root);
    res.add("HD0:CHITIN", Source::KeyFile, 0).expect("chitin.key");
    let folder = root.join("modules");
    let exists = |name: String| folder.join(name).is_file();
    if exists(format!("{module}.mod")) {
        res.add(&format!("MODULES:{module}"), Source::Encapsulated, 2).expect("module");
    } else {
        res.add(&format!("MODULES:{module}"), Source::Image, 0).expect("module");
        if exists(format!("{module}_s.rim")) {
            res.add(&format!("MODULES:{module}_s"), Source::Image, 0).expect("module _s");
        }
        if exists(format!("{module}_dlg.erf")) {
            res.add(&format!("MODULES:{module}_dlg"), Source::Encapsulated, 2).expect("module _dlg");
        }
    }
    res.add("OVERRIDE:", Source::Directory, 0).expect("override");
    res
}

fn area_name(res: &ResMan) -> Option<String> {
    let ifo = res.read("module", ext("ifo")).ok()??;
    let f = File::new(&ifo)?;
    let list = f.list(0, b"Mod_Area_list")?;
    let e = f.list_element(&list, 0)?;
    let name = f.resref(e, b"Area_Name", [0; 16]).1;
    Some(String::from_utf8_lossy(&name[..name.iter().position(|&b| b == 0).unwrap_or(16)]).to_ascii_lowercase())
}

/// One of the area's static boxes alone, to name what is in a walk's way.
struct OneBox<'a, W>(&'a tsl_sim::Area<W>, StaticBox);

impl<W> Statics for OneBox<'_, W> {
    fn box_count(&self) -> usize {
        1
    }

    fn static_box(&self, _: usize) -> StaticBox {
        self.1
    }

    fn door(&self, id: u32) -> Option<Option<u8>> {
        self.0.door(id)
    }

    fn walkmesh_clear(&self, id: u32, start: Vec3, end: Vec3, min_z: f32, max_z: f32, radius: f32, report: Option<&mut WalkHitInfo>) -> tsl_walkmesh::Checked<bool> {
        self.0.walkmesh_clear(id, start, end, min_z, max_z, radius, report)
    }
}

/// xorshift32: the same requests on every run.
struct Random(u32);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as usize % n.max(1)
    }
}

#[test]
fn paths_between_walkable_points_are_walkable() {
    let root = Path::new(INSTALL);
    if !root.join("chitin.key").is_file() {
        return;
    }
    let talk = TalkTable::new(std::fs::read(root.join("dialog.tlk")).expect("dialog.tlk"), None);
    let (mut requests, mut found, mut legs, mut creature_legs, mut door_legs, mut grazing, mut with_points, mut steps, mut grid) = (0, 0, 0, 0, 0, 0, 0, 0, 0);
    let mut outcomes = [0usize; 3];
    let modules: Vec<String> = match std::env::var("SIM_PATH_MODULES") {
        Ok(list) if list == "all" => {
            let mut all: Vec<String> = std::fs::read_dir(root.join("modules"))
                .expect("modules")
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase())
                .filter_map(|n| n.strip_suffix(".rim").or_else(|| n.strip_suffix(".mod")).map(str::to_string))
                .filter(|n| !n.ends_with("_s"))
                .collect();
            all.sort();
            all.dedup();
            all
        }
        Ok(list) => list.split(',').map(|m| m.trim().to_ascii_lowercase()).collect(),
        Err(_) => MODULES.iter().map(|m| m.to_string()).collect(),
    };
    for module in &modules {
        let module = module.as_str();
        let res = resources(root, module);
        let rules = TableSet::load(1, |name| res.read(name, ext("2da")).ok().flatten());
        let Some(name) = area_name(&res) else { continue };
        let (Ok(Some(are)), Ok(Some(git)), Ok(Some(lyt))) = (res.read(&name, ext("are")), res.read(&name, ResType(restype::GIT)), res.read(&name, ext("lyt"))) else {
            continue;
        };
        let surfacemat = TwoDA::parse(&res.read("surfacemat", ext("2da")).unwrap().expect("surfacemat.2da")).unwrap();
        let layout = Layout::parse(&lyt).expect("layout");
        let walkmesh = tsl_walkmesh::Area::new(&layout, SurfaceMaterials::from_2da(&surfacemat), |room| {
            res.read(room.as_str(), ext("wok"))?.map(|data| Walkmesh::parse(&data)).transpose()
        })
        .expect("walkmesh");
        let mut header = Area::new(ObjectId(AREA_ID));
        header.load_header(&File::new(&are).expect("ARE"), 0, &talk);
        let mut loaded = header.load_git(&File::new(&git).expect("GIT"), false, &mut ObjectIds::default(), &res, &talk, &rules);
        let mut area = tsl_sim::Area::new(header, walkmesh);
        let declined = area.place(&mut loaded, &rules, &|name, restype| res.read(name, restype).ok().flatten());
        assert!(declined.is_empty(), "{module}: {declined:?}");
        let points = match res.read(&name, ext("pth")) {
            Ok(Some(pth)) => PathPoints::parse(&pth).expect("PTH"),
            _ => PathPoints::default(),
        };
        with_points += usize::from(!points.points.is_empty());
        let mut paths = Paths::new(points);
        // Walkable face centres where the walker can stand.
        let mut centres: Vec<Vec3> = Vec::new();
        for room in &area.walkmesh.rooms {
            let Some(mesh) = &room.walkmesh else { continue };
            for f in (0..mesh.adjacency.len()).step_by(7) {
                let t = mesh.triangle(f);
                centres.push(std::array::from_fn(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0));
            }
        }
        let mut random = Random(0x9e37_79b9 ^ module.bytes().fold(0, |h, b| h * 31 + b as u32));
        for k in 0..12 {
            let walker = Walker::new(0x7f00_1000 + k, [0.3f32, 0.5, 0.6][k as usize % 3], 0.5, 2.0);
            let start = centres[random.below(centres.len())];
            let goal = centres[random.below(centres.len())];
            if !area.walkmesh.test_safe_location_point(&area, start, &walker).expect("safe") {
                continue;
            }
            let mut request = PathRequest::new(&walker, start, goal, AREA_ID, 0.0);
            // One request in four by the grid search alone, as without path points.
            let grid_only = k % 4 == 3;
            request.info.set(tsl_walkmesh::pathfind::field::GRID_ONLY, u32::from(grid_only));
            grid += usize::from(grid_only);
            let (outcome, _) = paths.plan(&area, &mut request, STEP_BUDGET).expect("plan");
            requests += 1;
            steps += request.info.u(tsl_walkmesh::pathfind::field::STEPS) as usize;
            outcomes[outcome as usize - 1] += 1;
            assert!(request.done() || outcome == Outcome::InProgress, "{module}: {outcome:?} not marked done");
            if outcome != Outcome::Done {
                continue;
            }
            found += 1;
            let waypoints = request.waypoints();
            assert!(waypoints.len() >= 2, "{module} request {k}: {waypoints:?}");
            // The search may have moved the start to a safe spot: the request's start then.
            let from = request.info.v(tsl_walkmesh::pathfind::field::START);
            assert_eq!(waypoints[0], [from[0], from[1]], "{module} request {k}: the path starts at the start");
            // Every leg walkable, each point at the walkmesh's height there.
            let mut at = from;
            for (i, leg) in waypoints.windows(2).enumerate() {
                let mut next = [leg[1][0], leg[1][1], at[2]];
                next[2] = tsl_walkmesh::compute_height(&area.walkmesh, next, false, None).expect("height").0;
                let line = tsl_walkmesh::test_direct_line(&area.walkmesh, at, next, walker.radius, walker.height, &mut WalkerObjects { objects: &area, walker: &walker })
                    .expect("direct line");
                legs += 1;
                match line {
                    DirectLine::Creature => creature_legs += 1,
                    // A door the walker will open: every object in the way a door that isn't
                    // static (the path-point search drops links through placeables and static
                    // doors, and keeps the rest).
                    DirectLine::Object => {
                        door_legs += 1;
                        let (low, high) = (at[2].min(next[2]) - 1000.0, at[2].max(next[2]) + 1000.0);
                        for b in &area.statics {
                            let (clear, _) = tsl_walkmesh::no_non_walk_polys_detailed(&OneBox(&area, *b), at, next, low, high, walker.radius, &[], None, false).expect("objects");
                            if !clear {
                                let door = match area.get(ObjectId(b.id)) {
                                    Some(Thing::Door(d)) => d.is_static == 0,
                                    _ => false,
                                };
                                assert!(door, "{module} request {k} leg {i}: object {:#x} in the way from {at:?} to {next:?}", b.id);
                            }
                        }
                    }
                    DirectLine::Clear => {}
                    // The smoothing tests the cuts it makes, not every piece they leave: a leg
                    // can graze a wall inside the creature's radius (the game's walk slides along
                    // it). Half the radius must pass.
                    DirectLine::Blocked => {
                        grazing += 1;
                        let thinner = tsl_walkmesh::test_direct_line(&area.walkmesh, at, next, walker.radius / 2.0, walker.height, &mut WalkerObjects { objects: &area, walker: &walker })
                            .expect("direct line");
                        assert!(matches!(thinner, DirectLine::Clear | DirectLine::Creature | DirectLine::Object), "{module} request {k} leg {i}: {thinner:?} at half the radius from {at:?} to {next:?} on {waypoints:?}");
                    }
                    _ => panic!("{module} request {k} leg {i}: {line:?} from {at:?} to {next:?} on {waypoints:?}"),
                }
                at = next;
            }
        }
    }
    eprintln!(
        "{requests} requests ({grid} by grid only) in {} areas ({with_points} with path points), {steps} steps: done {}, failed {}, still searching {}; {found} paths, {legs} legs ({creature_legs} past a creature, {door_legs} through a door to open, {grazing} grazing a wall)",
        modules.len(),
        outcomes[1],
        outcomes[2],
        outcomes[0]
    );
    if requests > 0 {
        assert!(found * 2 >= requests, "most requests between walkable points find a path");
        assert!(grazing * 100 <= legs, "{grazing} of {legs} legs graze a wall");
    }
}
