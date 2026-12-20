//! object_life's lifts over the install and the test saves: every module GIT loaded through the
//! standalone constructors and LoadFromTemplate (tsl-world's LoadGIT runs them), and what the standalone flow
//! answer for every object it makes; every saved GIT's placeables against the Static flag the
//! game saved. Without the install or the saves the tests pass without checking anything.
//!
//! - A placeable handed OBJECT_INVALID (a module GIT's entry has no ObjectId) is never static
//! : every module
//! placeable loads non-static, whatever its template says, and the game's saves agree (a
//! saved placeable's Static is what its first load left).
//! - Every module trigger has points (CSWSTrigger::AddToArea's reads point 0
//! whatever the count), a box the nearest-spot grid can step through, and the
//! constructor's hidden-trap animation.
//! - Every module object's constructor fields hold over the loaded object where no loader writes
//! them (the doors' and placeables' runtime fields).

use std::collections::BTreeMap;
use std::path::Path;

use tsl_formats::ResType;
use tsl_formats::archive::Archive;
use tsl_formats::erf::Erf;
use tsl_resman::{Kind as Source, ResMan};
use tsl_world::gff::{File, Reader, Reads};
use tsl_world::git::restype;
use tsl_world::object_life::{door, placeable, trigger};
use tsl_world::talk::TalkTable;
use tsl_world::{Area, INVALID, ObjectIds, TableSet};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };
const SAVES: &str = match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" };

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
    let ifo = res.read("module", ResType::from_extension("ifo").expect("ifo")).ok()??;
    let f = File::new(&ifo)?;
    let list = f.list(0, b"Mod_Area_list")?;
    let e = f.list_element(&list, 0)?;
    let name = f.resref(e, b"Area_Name", [0; 16]).1;
    Some(String::from_utf8_lossy(&name[..name.iter().position(|&b| b == 0).unwrap_or(16)]).to_ascii_lowercase())
}

#[test]
fn every_module_object_through_flow() {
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
    let Ok(tlk) = std::fs::read(root.join("dialog.tlk")) else { return };
    let talk = TalkTable::new(tlk, None);
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut flat = Vec::new();
    for module in &modules {
        let res = resources(root, module);
        let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
        let Some(name) = area_name(&res) else { continue };
        let (Ok(Some(are)), Ok(Some(git))) = (res.read(&name, ResType::from_extension("are").expect("are")), res.read(&name, ResType(restype::GIT))) else { continue };
        let mut area = Area::new(INVALID);
        area.load_header(&File::new(&are).expect("ARE"), 0, &talk);
        let mut ids = ObjectIds::default();
        let out = area.load_git(&File::new(&git).expect("GIT"), false, &mut ids, &res, &talk, &rules);
        *counts.entry("modules").or_default() += 1;
        for p in &out.placeables {
            // Handed OBJECT_INVALID: never static, so not static.
            assert_eq!((p.never_static, p.is_static), (1, 0), "{module}: placeable {:?}", String::from_utf8_lossy(&p.object.tag));
            // The constructor's runtime fields hold after the loaders (none of them writes these).
            let l = placeable::PlaceableLife::default();
            let fresh = placeable::constructed(p, &l);
            assert!(fresh.contains(&(placeable::field::EFFECT_SPELL, tsl_world::object_life::Value::Dword(u32::MAX))));
            *counts.entry("placeables").or_default() += 1;
        }
        for t in &out.triggers {
            assert_eq!(t.object.animation, trigger::TRAP_HIDDEN, "{module}: trigger animation");
            let mut l = trigger::TriggerLife::default();
            let b = trigger::bounds(t, &mut l).unwrap_or_else(|_| panic!("{module}: a trigger without points ({:?})", String::from_utf8_lossy(&t.object.tag)));
            assert!(b[0] <= b[2] && b[1] <= b[3], "{module}: {b:?}");
            *counts.entry("triggers").or_default() += 1;
            if b[0] == b[2] || b[1] == b[3] {
                // A flat box: would never return on it.
                *counts.entry("flat trigger boxes").or_default() += 1;
                flat.push(format!("{module} {} (transition {})", String::from_utf8_lossy(&t.object.tag), t.is_transition));
            }
        }
        for d in &out.doors {
            // The DC helpers agree with the loader's defaults on every door.
            assert_eq!(door::disarm_dc(d, 1), d.disarm_dc.max(1));
            *counts.entry("doors").or_default() += 1;
        }
        *counts.entry("waypoints").or_default() += out.waypoints.len();
    }
    eprintln!("{counts:?}; flat boxes: {flat:?}");
    // Seven, one of them a transition (403dxn's to_410, to another module): (only
    // CSWSModule::SetIntraAreaGoal asks it) would never return on them; the standalone flow declines.
    assert!(flat.len() <= 7, "{flat:?}");
}

/// The GITs of every module in every save folder there.
fn saved_gits() -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let Ok(folders) = std::fs::read_dir(SAVES) else { return out };
    let git = ResType::from_extension("git").expect("git");
    let sav = ResType::from_extension("sav").expect("sav");
    for folder in folders.flatten() {
        let path = folder.path().join("SAVEGAME.sav");
        let Ok(archive) = Archive::open(&path) else { continue };
        for entry in archive.entries.iter().filter(|e| e.restype == sav) {
            let Ok(bytes) = archive.read(entry) else { continue };
            let Ok(module) = Erf::parse(bytes) else { continue };
            for g in module.entries.iter().filter(|e| e.restype == git) {
                if let Ok(data) = module.read(g) {
                    out.push((format!("{} {}", folder.file_name().to_string_lossy(), g.file_name()), data.to_vec()));
                }
            }
        }
    }
    out
}

/// The game's saves: every placeable's Static as the game saved it. A placeable a module GIT made
/// is non-static from its first load on, so the saves hold Static 1
/// only for placeables some other path made static.
#[test]
fn the_saves_keep_module_placeables_non_static() {
    let gits = saved_gits();
    if gits.is_empty() {
        return;
    }
    let (mut placeables, mut static_ones) = (0usize, 0usize);
    let mut examples = Vec::new();
    for (where_, bytes) in &gits {
        let f = File::new(bytes).expect("GIT");
        let Some(list) = f.list(0, b"Placeable List") else { continue };
        for i in 0..f.list_count(&list) {
            let Some(e) = f.list_element(&list, i) else { continue };
            placeables += 1;
            let (found, s) = f.byte(e, "Static", 0);
            if found && s != 0 {
                static_ones += 1;
                if examples.len() < 5 {
                    examples.push(format!("{where_}: {:?}", String::from_utf8_lossy(&f.text(e, "Tag", b"").1)));
                }
            }
        }
    }
    eprintln!("{} saved GITs, {placeables} placeables, {static_ones} saved static: {examples:?}", gits.len());
    assert_eq!(static_ones, 0, "the game saved static placeables: {examples:?}");
}
