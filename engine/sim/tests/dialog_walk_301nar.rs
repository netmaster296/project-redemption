//! The co-op conversation test sends the guest's creature to a speaker 38 m away; the dialog action
//! runs it to halfway (AIActionDialogObject) and a wandering commoner (nscommal) stepped in its
//! way at (-63.79, 23.99), so the walk asked for a new path from there and was refused for 130 s
//! (the host's log: actions [0x1e 0x18] and [0x1 0x18] alternating, the pathfinder called 30 times
//! a second). Not a Rust fault: the game's own answers Failed for the same request
//! (`ORACLE_PATH_REQUEST="-63.79,23.99,9.67,-57.2,12.9,9.67,0.5" walkmesh-reference --paths 301nar`
//! outcome 3 with a generous and a tight budget), and so does tsl-walkmesh's. The same route
//! planned from the corridor's west end (where the test starts) finds the long way round.
//! Without the install it passes without checking anything.

use std::path::Path;

use tsl_formats::ResType;
use tsl_formats::bwm::Walkmesh;
use tsl_formats::lyt::Layout;
use tsl_formats::twoda::TwoDA;
use tsl_resman::{Kind as Source, ResMan};
use tsl_sim::path::{PathPoints, PathRequest, Paths, STEP_BUDGET};
use tsl_walkmesh::pathfind::Outcome;
use tsl_walkmesh::{SurfaceMaterials, Walker};
use tsl_world::git::restype;
use tsl_world::gff::{File, Reader};
use tsl_world::talk::TalkTable;
use tsl_world::{Area, ObjectId, ObjectIds, TableSet};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };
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


fn path<W: tsl_sim::Walkmesh>(area: &tsl_sim::Area<W>, paths: &mut Paths, from: [f32; 3], to: [f32; 3]) -> Outcome {
    let walker = Walker::new(0x7f00_2000, 0.5, 0.5, 2.0);
    let mut request = PathRequest::new(&walker, from, to, AREA_ID, 0.0);
    paths.plan(area, &mut request, STEP_BUDGET).expect("plan").0
}

#[test]
fn a_walk_replanned_from_the_market_corridor_has_no_path() {
    let root = Path::new(INSTALL);
    if !root.join("chitin.key").is_file() {
        return;
    }
    let talk = TalkTable::new(std::fs::read(root.join("dialog.tlk")).expect("dialog.tlk"), None);
    let res = resources(root, "301nar");
    let rules = TableSet::load(1, |name| res.read(name, ext("2da")).ok().flatten());
    let name = area_name(&res).expect("area");
    let are = res.read(&name, ext("are")).unwrap().unwrap();
    let git = res.read(&name, ResType(restype::GIT)).unwrap().unwrap();
    let lyt = res.read(&name, ext("lyt")).unwrap().unwrap();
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
    assert!(declined.is_empty(), "{declined:?}");
    let mut paths = Paths::new(PathPoints::parse(&res.read(&name, ext("pth")).unwrap().unwrap()).expect("PTH"));

    let start = [-109.46, 24.84, 9.67];
    let stood = [-63.79, 23.99, 9.67];
    let corridor_end = [-57.2, 12.9, 9.67];
    let tienn = [-75.88, 6.52, 9.67];
    // The test's own walk, from the corridor's west end: round by x = -57 and the south.
    assert_eq!(path(&area, &mut paths, start, corridor_end), Outcome::Done);
    assert_eq!(path(&area, &mut paths, start, tienn), Outcome::Done);
    // From where the commoner stopped the guest's creature: no way on, as the game answers.
    assert_eq!(path(&area, &mut paths, stood, corridor_end), Outcome::Failed);
    assert_eq!(path(&area, &mut paths, stood, tienn), Outcome::Failed);
}
