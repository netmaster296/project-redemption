//! CSWSArea::LoadPathPoints (tsl-module's lift over tsl-world's reader) over every module's
//! .pth in the install. The game's own result is the runtime `module` shadow; these check what the
//! file itself must satisfy for the game's pathfinder to be able to read it. Without the install
//! the test passes without checking anything.

use std::path::Path;

use tsl_formats::ResType;
use tsl_resman::{Kind as Source, ResMan};
use tsl_world::gff::{File, Reader};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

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
    let ifo = res.read("module", ResType::from_extension("ifo").expect("ifo")).ok()??;
    let f = File::new(&ifo)?;
    let list = f.list(0, b"Mod_Area_list")?;
    let e = f.list_element(&list, 0)?;
    let name = f.resref(e, b"Area_Name", [0; 16]).1;
    Some(String::from_utf8_lossy(&name[..name.iter().position(|&b| b == 0).unwrap_or(16)]).to_ascii_lowercase())
}


#[test]
fn every_modules_path_points_load_whole() {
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
    let (mut files, mut points, mut connections) = (0, 0, 0);
    for module in &modules {
        let res = resources(root, module);
        let Some(name) = area_name(&res) else { continue };
        let Ok(Some(pth)) = res.read(&name, ResType(3003)) else { continue };
        let file = File::new(&pth).expect("PTH");
        let data = tsl_world::path_points::load_path_points(&file);
        files += 1;
        // Every element is read (the file has only structs of ids 2 and 3), every field is there.
        assert!(data.points.iter().all(Option::is_some), "{module}: a point not read");
        assert!(data.connections.iter().all(Option::is_some), "{module}: a connection not read");
        // A Path_Points list of 0 ends the function with; else every field is there.
        let want = if data.point_count == Some(0) { 0 } else { 1 };
        assert_eq!(data.answer, want, "{module}: the answer (a field missing from the file, or an empty Path_Points)");
        assert_eq!(data.point_count, Some(data.points.len() as u32), "{module}:");
        // Each point's connections lie inside the connection list, and lead to points.
        let n = data.points.len() as u32;
        for (i, p) in data.points.iter().flatten().enumerate() {
            assert!((p[3] as usize + p[2] as usize) <= data.connections.len(), "{module}: point {i}'s connections run past the list");
        }
        assert!(data.connections.iter().flatten().all(|&d| d < n), "{module}: a connection leads past the points");
        points += data.points.len();
        connections += data.connections.len();
    }
    eprintln!("{files} .pth files: {points} points, {connections} connections, every field there, every connection inside");
}
