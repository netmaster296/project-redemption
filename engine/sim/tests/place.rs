//! Placement off the game, over the install's modules: every module's GIT loaded by tsl-world
//! and placed by tsl-sim on the area's own walkmesh. The game's own placement is the runtime
//! placement check; this checks that every GIT places (nothing declined), that the area's list
//! holds every object sorted by x, and that a creature left where the GIT put it stands at the
//! walkmesh's height there. Without the install it passes without checking anything.

use std::path::Path;

use tsl_formats::ResType;
use tsl_formats::bwm::Walkmesh;
use tsl_formats::lyt::Layout;
use tsl_formats::twoda::TwoDA;
use tsl_resman::{Kind as Source, ResMan};
use tsl_walkmesh::SurfaceMaterials;
use tsl_world::git::restype;
use tsl_world::gff::{File, Reader};
use tsl_world::talk::TalkTable;
use tsl_world::{Area, INVALID, ObjectIds, TableSet};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

fn ext(e: &str) -> ResType {
    ResType::from_extension(e).expect("known extension")
}

/// The game's sources with `module` loaded: chitin.key, the module (its .mod, or its .rim,
/// _s.rim and _dlg.erf), override/.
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

/// The module's area (module.ifo's first Mod_Area_list entry).
fn area_name(res: &ResMan) -> Option<String> {
    let ifo = res.read("module", ext("ifo")).ok()??;
    let f = File::new(&ifo)?;
    let list = f.list(0, b"Mod_Area_list")?;
    let e = f.list_element(&list, 0)?;
    let name = f.resref(e, b"Area_Name", [0; 16]).1;
    Some(String::from_utf8_lossy(&name[..name.iter().position(|&b| b == 0).unwrap_or(16)]).to_ascii_lowercase())
}

#[test]
fn every_module_git_places() {
    let root = Path::new(INSTALL);
    let Ok(dir) = std::fs::read_dir(root.join("modules")) else { return };
    let mut modules: Vec<String> = dir
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase())
        .filter_map(|n| n.strip_suffix(".rim").or_else(|| n.strip_suffix(".mod")).map(str::to_string))
        .filter(|n| !n.ends_with("_s"))
        .collect();
    modules.sort();
    modules.dedup();
    let talk = TalkTable::new(std::fs::read(root.join("dialog.tlk")).expect("dialog.tlk"), None);
    let (mut areas, mut objects, mut creatures, mut moved, mut no_room, mut statics) = (0, 0, 0, 0, 0, 0);
    let (mut doors, mut unwalled) = (0, Vec::new());
    for module in &modules {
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
        let mut header = Area::new(INVALID);
        header.load_header(&File::new(&are).expect("ARE"), 0, &talk);
        let mut loaded = header.load_git(&File::new(&git).expect("GIT"), false, &mut ObjectIds::default(), &res, &talk, &rules);
        let from_git: Vec<_> = loaded.creatures.iter().map(|c| (c.object.id, c.object.position())).collect();
        let kept = loaded.constructed.iter().filter(|c| c.kept && c.kind != tsl_world::git::Kind::Item).count() + loaded.items.len();
        let door_count = loaded.doors.len();
        let mut area = tsl_sim::Area::new(header, walkmesh);
        let declined = area.place(&mut loaded, &rules, &|name, restype| res.read(name, restype).ok().flatten());
        assert!(declined.is_empty(), "{module}: {declined:?}");
        // Every object of the area (an area's items, not inventories) once, sorted by x.
        assert_eq!(area.list.len(), area.objects.len(), "{module}");
        assert!(area.list.len() <= kept, "{module}");
        let xs: Vec<f32> = area.list.iter().map(|id| area.objects[id].object().position()[0]).collect();
        assert!(xs.windows(2).all(|w| w[0] <= w[1]), "{module}: the list isn't sorted by x");
        for (id, at) in from_git {
            let c = area.creature(id).expect("placed");
            let now = c.data.object.position();
            creatures += 1;
            if now[..2] != at[..2] {
                moved += 1;
            } else {
                // Where it was, at the height of the face under it, or nowhere safe nearby.
                let (z, _) = tsl_walkmesh::compute_height(&area.walkmesh, at, true, None).expect("height");
                if now[2] != z {
                    assert_eq!(now, at, "{module}: creature {:#x}", id.0);
                    no_room += 1;
                }
            }
        }
        // A box for every door with its three walkmeshes and every placeable with one, around
        // what it stands on.
        for b in &area.statics {
            assert!((0..3).all(|i| b.min[i] <= b.max[i]), "{module}: box {b:?}");
        }
        statics += area.statics.len();
        // Every door with its three walkmeshes (the model from doortypes.2da or genericdoors.2da),
        // so a box and the outline around the closed one.
        if area.door_outlines.len() != door_count {
            unwalled.push(format!("{module}: {} of {door_count} doors", door_count - area.door_outlines.len()));
        }
        doors += door_count;
        areas += 1;
        objects += area.list.len();
    }
    eprintln!("{areas} areas, {objects} objects placed ({statics} door and placeable boxes); {creatures} creatures, {moved} moved by ComputeSafeLocation, {no_room} with no room near");
    eprintln!("{doors} doors, without their walkmeshes: {unwalled:?}");
    assert!(unwalled.is_empty(), "doors without their walkmeshes: {unwalled:?}");
}

/// A module's area placed by tsl-sim, as in `every_module_git_places`.
fn placed_area(root: &Path, module: &str, talk: &TalkTable) -> Option<tsl_sim::Area<tsl_walkmesh::Area>> {
    let res = resources(root, module);
    let rules = TableSet::load(1, |name| res.read(name, ext("2da")).ok().flatten());
    let name = area_name(&res)?;
    let (are, git, lyt) = (res.read(&name, ext("are")).ok()??, res.read(&name, ResType(restype::GIT)).ok()??, res.read(&name, ext("lyt")).ok()??);
    let surfacemat = TwoDA::parse(&res.read("surfacemat", ext("2da")).ok()??).ok()?;
    let layout = Layout::parse(&lyt).ok()?;
    let walkmesh = tsl_walkmesh::Area::new(&layout, SurfaceMaterials::from_2da(&surfacemat), |room| {
        res.read(room.as_str(), ext("wok"))?.map(|data| Walkmesh::parse(&data)).transpose()
    })
    .ok()?;
    let mut header = Area::new(INVALID);
    header.load_header(&File::new(&are)?, 0, talk);
    let mut loaded = header.load_git(&File::new(&git)?, false, &mut ObjectIds::default(), &res, talk, &rules);
    let mut area = tsl_sim::Area::new(header, walkmesh);
    area.place(&mut loaded, &rules, &|name, restype| res.read(name, restype).ok().flatten());
    Some(area)
}

#[test]
fn closed_doors_stop_a_walk_through_them() {
    let root = Path::new(INSTALL);
    let Ok(tlk) = std::fs::read(root.join("dialog.tlk")) else { return };
    let talk = TalkTable::new(tlk, None);
    let walker = tsl_walkmesh::Walker::new(tsl_walkmesh::NO_OBJECT, 0.25, 0.3, 1.8);
    let (mut doors, mut stopped, mut opened) = (0, 0, 0);
    for module in ["101per", "203tel", "301nar", "601dan"] {
        let Some(mut area) = placed_area(root, module, &talk) else { continue };
        let ids: Vec<_> = area.list.clone();
        for id in ids {
            let Some(tsl_sim::Thing::Door(d)) = area.objects.get(&id) else { continue };
            if d.open_state != 0 || !area.statics.iter().any(|b| b.id == d.object.id.0) {
                continue;
            }
            // From 1.5 in front of the door to 1.5 behind it, at the walkmesh's height.
            let [x, y, z] = d.object.position();
            let [fx, fy, _] = d.object.orientation();
            let point = |s: f32| {
                let p = [x + fx * s, y + fy * s, z];
                tsl_walkmesh::compute_height(&area.walkmesh, p, true, None).ok().map(|(h, _)| [p[0], p[1], h])
            };
            let (Some(a), Some(b)) = (point(1.5), point(-1.5)) else { continue };
            let walls = tsl_walkmesh::test_direct_line(&area.walkmesh, a, b, walker.radius, walker.height, &mut tsl_walkmesh::NoObjects).unwrap();
            if walls != tsl_walkmesh::DirectLine::Clear {
                continue;
            }
            doors += 1;
            let through = |area: &tsl_sim::Area<tsl_walkmesh::Area>| {
                let mut objects = tsl_walkmesh::WalkerObjects { objects: area, walker: &walker };
                tsl_walkmesh::test_direct_line(&area.walkmesh, a, b, walker.radius, walker.height, &mut objects).unwrap()
            };
            if through(&area) == tsl_walkmesh::DirectLine::Object {
                stopped += 1;
            }
            // Opened from where the walk starts: still closed to the walk until the door's state
            // takes effect, then open.
            let state = area.open_door(id, Some(a));
            assert_eq!(through(&area), tsl_walkmesh::DirectLine::Object, "{module} {:#x}: before the commit", id.0);
            area.commit_door(id);
            // The door itself out of the way (another object may stand in the doorway).
            use tsl_walkmesh::Statics;
            let clear = area.walkmesh_clear(id.0, a, b, -1000.0, 1000.0, walker.radius, None).unwrap();
            if state.is_some() && clear {
                opened += 1;
            }
        }
    }
    eprintln!("{doors} closed doors with a clear walkmesh through them, {stopped} stopped by the door, {opened} out of the way once opened");
    assert!(doors > 0 && stopped == doors && opened == doors, "{stopped} and {opened} of {doors}");
}

/// Regression for `#184`: `204tel`'s Ithorian Greeter (`c_ithorian003`, authored in `204tel.git`
/// at `(-43.644, -27.538)` tucked `0.22 m` behind `plc_desk2`) MUST remain squarely behind his
/// reception desk after `Area::place` instead of being shoved off to the side by `plc_desk2.pwk`!
#[test]
fn telos_ithorian_greeter_stays_behind_reception_desk() {
    let root = Path::new(INSTALL);
    let Ok(tlk) = std::fs::read(root.join("dialog.tlk")) else { return };
    let talk = TalkTable::new(tlk, None);
    let Some(area) = placed_area(root, "204tel", &talk) else { return };
    let target = [-43.644f32, -27.538f32];
    let nearest = area
        .objects
        .values()
        .filter_map(|t| match t {
            tsl_sim::Thing::Creature(c) => {
                let p = c.data.object.position();
                let d = ((p[0] - target[0]).powi(2) + (p[1] - target[1]).powi(2)).sqrt();
                Some((d, p, String::from_utf8_lossy(&c.data.object.tag).into_owned()))
            }
            _ => None,
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .expect("creatures in 204tel");
    assert!(
        nearest.0 < 0.15,
        "Ithorian Greeter must stay behind plc_desk2 near ({:.3}, {:.3}); nearest creature '{}' was at ({:.3}, {:.3}) (drift {:.3}m)",
        target[0],
        target[1],
        nearest.2,
        nearest.1[0],
        nearest.1[1],
        nearest.0
    );
}
