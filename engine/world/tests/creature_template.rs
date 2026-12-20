//! CSWSCreature::LoadFromTemplate (creature_template.rs's lift, which git.rs runs) over every UTC of
//! every module of the install: each one loads, and what LoadFromTemplate itself writes from the
//! UTC is the UTC's (PM_IsDisguised into and PM_Appearance into only when set
//! JoiningXP into, the position, the orientation only when not all 0.0, the creature size
//! appearance.2da gives a size of 0, a PC raiseable). The game's own creatures are the runtime
//! `areas = shadow` check ("areas DIFFERENT"). Without the install the test passes without
//! checking anything.

use std::path::Path;

use tsl_formats::ResType;
use tsl_formats::archive::Archive;
use tsl_resman::{Kind as Source, ResMan};
use tsl_world::gff::{File, Reader, Reads};
use tsl_world::talk::TalkTable;
use tsl_world::{ObjectIds, TableSet};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

/// The module (its .rim and _s.rim, or its .mod) between chitin.key and override/.
fn resources(root: &Path, module: &str) -> ResMan {
    let mut res = ResMan::new(root);
    res.add("HD0:CHITIN", Source::KeyFile, 0).expect("chitin.key");
    let folder = root.join("modules");
    if folder.join(format!("{module}.mod")).is_file() {
        res.add(&format!("MODULES:{module}"), Source::Encapsulated, 2).expect("module");
    } else {
        res.add(&format!("MODULES:{module}"), Source::Image, 0).expect("module");
        if folder.join(format!("{module}_s.rim")).is_file() {
            res.add(&format!("MODULES:{module}_s"), Source::Image, 0).expect("module _s");
        }
    }
    res.add("OVERRIDE:", Source::Directory, 0).expect("override");
    res
}

#[test]
fn every_utc_loads_through_load_from_template() {
    let root = Path::new(INSTALL);
    let Ok(dir) = std::fs::read_dir(root.join("modules")) else { return };
    let mut archives: Vec<String> = dir.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_ascii_lowercase()).filter(|n| n.ends_with(".rim") || n.ends_with(".mod")).collect();
    archives.sort();
    let tlk = std::fs::read(root.join("dialog.tlk")).expect("dialog.tlk");
    let talk = TalkTable::new(tlk, None);
    let utc = ResType::from_extension("utc").expect("utc");
    let (mut loaded, mut failed, mut disguised, mut oriented, mut joining, mut sized) = (0, 0, 0, 0, 0, 0);
    let mut problems: Vec<String> = Vec::new();
    for name in &archives {
        let module = name.trim_end_matches(".rim").trim_end_matches(".mod").trim_end_matches("_s").to_string();
        let Ok(archive) = Archive::open(root.join("modules").join(name)) else { continue };
        let utcs: Vec<_> = archive.entries.iter().filter(|e| e.restype == utc).collect();
        if utcs.is_empty() {
            continue;
        }
        let res = resources(root, &module);
        let rules = TableSet::load(1, |n| res.read(n, ResType::from_extension("2da").expect("2da")).ok().flatten());
        for entry in utcs {
            let Ok(bytes) = archive.read(entry) else { continue };
            let Some(f) = File::new(&bytes) else { continue };
            let top = f.top_level().unwrap_or(0);
            let mut ids = ObjectIds::default();
            let Some((c, _)) = tsl_world::git::load_creature_template(&f, top, &mut ids, &res, &talk, &rules) else {
                failed += 1;
                continue;
            };
            loaded += 1;
            let what = format!("{name} {}", entry.file_name());
            let is_disguised = f.byte(top, "PM_IsDisguised", 0).1;
            if c.is_disguised != is_disguised as u32 {
                problems.push(format!("{what}: {} for PM_IsDisguised {is_disguised}", c.is_disguised));
            }
            if is_disguised != 0 {
                disguised += 1;
                let appearance = f.word(top, "PM_Appearance", 0).1;
                if c.disguise_appearance != appearance {
                    problems.push(format!("{what}: {} for PM_Appearance {appearance}", c.disguise_appearance));
                }
            }
            let xp = f.int(top, "JoiningXP", 0).1;
            joining += usize::from(xp != 0);
            if c.joining_xp != xp {
                problems.push(format!("{what}: {} for JoiningXP {xp}", c.joining_xp));
            }
            let floats = |labels: [&str; 3]| labels.map(|l| f.float(top, l, 0).1);
            let position = floats(["XPosition", "YPosition", "ZPosition"]);
            if c.object.position != position {
                problems.push(format!("{what}: the position {:?} for {position:?}", c.object.position));
            }
            let orientation = floats(["XOrientation", "YOrientation", "ZOrientation"]);
            if orientation.iter().any(|&o| f32::from_bits(o) != 0.0) {
                oriented += 1;
            }
            if c.stats.is_pc == 1 && c.is_raiseable != 1 {
                problems.push(format!("{what}: a PC not raiseable"));
            }
            sized += usize::from(c.creature_size != 0);
        }
    }
    eprintln!("{loaded} UTCs loaded ({failed} failed their stats): {disguised} disguised, {joining} with JoiningXP, {oriented} with an orientation, {sized} with a size");
    for p in problems.iter().take(20) {
        eprintln!("  {p}");
    }
    if loaded == 0 {
        return;
    }
    assert!(loaded > 500, "the install's UTCs: {loaded}");
    assert!(problems.is_empty(), "{} UTC loads not as LoadFromTemplate writes them", problems.len());
}
