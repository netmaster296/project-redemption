//! LoadGIT off the game, over the install's modules (a first load: templates, every id new) and
//! the test-save library's saved GITs (each object a full struct keeping its saved id). The
//! game's own results are the runtime GIT check; these check that every GIT loads, that ids come
//! out in constructor order, and that a saved GIT keeps every object. Without the install or
//! the saves the tests pass without checking anything.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::Ordering;

use tsl_formats::ResType;
use tsl_formats::archive::Archive;
use tsl_formats::erf::Erf;
use tsl_resman::{Kind as Source, ResMan};
use tsl_world::git::{Kind, restype};
use tsl_world::gff::{File, Reader, Reads};
use tsl_world::talk::TalkTable;
use tsl_world::{Area, Git, INVALID, ObjectId, ObjectIds, TableSet};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };
const SAVES: &str = match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" };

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

fn count(git: &Git, totals: &mut BTreeMap<String, (usize, usize)>) {
    for c in &git.constructed {
        let t = totals.entry(format!("{:?}", c.kind)).or_default();
        t.0 += 1;
        t.1 += usize::from(!c.kept);
    }
}

#[test]
fn every_module_git_loads() {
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
    let tlk = std::fs::read(root.join("dialog.tlk")).expect("dialog.tlk");
    let talk = TalkTable::new(tlk, None);
    let (mut loaded, mut objects) = (0, 0);
    let mut totals = BTreeMap::new();
    let mut missing: Vec<String> = Vec::new();
    for module in &modules {
        let res = resources(root, module);
        let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
        let Some(name) = area_name(&res) else { continue };
        let (Ok(Some(are)), Ok(Some(git))) = (res.read(&name, ResType::from_extension("are").expect("are")), res.read(&name, ResType(restype::GIT))) else { continue };
        let mut area = Area::new(INVALID);
        area.load_header(&File::new(&are).expect("ARE"), 0, &talk);
        let mut ids = ObjectIds::default();
        let out = area.load_git(&File::new(&git).expect("GIT"), false, &mut ids, &res, &talk, &rules);
        assert!(out.use_templates, "{module}: a module's GIT says UseTemplates");
        // Every id new, in constructor order.
        for (n, c) in out.constructed.iter().enumerate() {
            assert_eq!(c.id, ObjectId(n as u32), "{module}: constructor call {n} ({:?})", c.kind);
        }
        assert_eq!(ids.next_object[0] as usize, out.constructed.len(), "{module}: the counter after");
        let kept = |k: Kind| out.constructed.iter().filter(|c| c.kind == k && c.kept).count();
        assert_eq!(kept(Kind::Creature), out.creatures.len(), "{module}");
        assert_eq!(kept(Kind::Door), out.doors.len(), "{module}");
        assert_eq!(kept(Kind::Placeable), out.placeables.len(), "{module}");
        missing.extend(out.constructed.iter().filter(|c| !c.kept && c.kind != Kind::Item).map(|c| format!("{module} {:?}", c.kind)));
        count(&out, &mut totals);
        loaded += 1;
        objects += out.constructed.len();
    }
    eprintln!("{loaded} module GITs, {objects} objects made: {totals:?} (made, deleted)");
    eprintln!("deleted (no template, or a failed load): {missing:?}");
}

/// The GITs of every module in every save folder there: (where, bytes).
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

#[test]
fn every_saved_git_keeps_its_objects() {
    let gits = saved_gits();
    if gits.is_empty() {
        return;
    }
    let root = Path::new(INSTALL);
    let Ok(tlk) = std::fs::read(root.join("dialog.tlk")) else { return };
    let talk = TalkTable::new(tlk, None);
    let res = resources(root, "001ebo");
    let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
    let mut totals = BTreeMap::new();
    for (where_, bytes) in &gits {
        let f = File::new(bytes).expect("GIT");
        let mut ids = ObjectIds::default();
        let out = Area::new(INVALID).load_git(&f, true, &mut ids, &res, &talk, &rules);
        assert!(!out.use_templates, "{where_}: a saved GIT has its objects");
        for c in &out.constructed {
            assert!(c.kept, "{where_}: {:?} {:#x} deleted", c.kind, c.id.0);
            assert_ne!(c.id, INVALID, "{where_}: a saved object without an id");
        }
        count(&out, &mut totals);
    }
    eprintln!("{} saved GITs: {totals:?} (made, deleted)", gits.len());
}

/// Every saved creature loaded again over itself, as the runtime areas self-test predicts it
/// again over the loaded creature: LoadCreature with the lists its loaders append to as the
/// constructor leaves them (`clear_loaded_lists`) comes out as the first load did, the effects
/// through their handlers both times (each load from the same effect id counter: the racial
/// type effect takes its id from it). (Over the creature as loaded, the effects LoadObjectState
/// applies came twice and the maximums' change from the feats wasn't moved into the current hit
/// points: the self-test's "predicted 6, holds 5" and HK-50's current hit points.)
#[test]
fn a_saved_creature_loads_again_over_itself_as_it_first_loaded() {
    let gits = saved_gits();
    let root = Path::new(INSTALL);
    let Ok(tlk) = std::fs::read(root.join("dialog.tlk")) else { return };
    if gits.is_empty() {
        return;
    }
    let talk = TalkTable::new(tlk, None);
    let res = resources(root, "001ebo");
    let mut rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
    // The DLL's prediction of LoadCreature (`Creature::load`): the equipping is the game's there
    // (the effects' handlers run either way).
    rules.load_handlers = false;
    let (mut creatures, mut effects, mut raw_different) = (0, 0, 0);
    for (where_, bytes) in &gits {
        let f = File::new(bytes).expect("GIT");
        let Some(list) = f.list(0, b"Creature List") else { continue };
        for i in 0..f.list_count(&list) {
            let Some(e) = f.list_element(&list, i) else { continue };
            let ids_from = rules.effect_counter.load(Ordering::Relaxed);
            let (first, _) = tsl_world::git::load_saved_creature(&f, e, &mut ObjectIds::default(), &res, &talk, &rules);
            if first.stats_error != 0 {
                continue;
            }
            creatures += 1;
            effects += first.effects.len();
            assert!(first.effects.iter().any(|x| x.kind == tsl_world::effects::RACE_EFFECT), "{where_}: no racial type effect");
            let mut again = first.clone();
            again.clear_loaded_lists();
            rules.effect_counter.store(ids_from, Ordering::Relaxed);
            again.load(&f, e, true, &talk, &rules);
            assert_eq!(again, first, "{where_}: creature {:#x}", first.object.id.0);
            // Over the creature as it holds itself: not the same.
            let mut raw = first.clone();
            rules.effect_counter.store(ids_from, Ordering::Relaxed);
            raw.load(&f, e, true, &talk, &rules);
            raw_different += usize::from(raw != first);
        }
    }
    eprintln!("{creatures} saved creatures loaded again over themselves ({effects} effects), the same; {raw_different} not over the loaded lists");
    assert!(creatures > 0 && raw_different > 0);
}

/// CSWRules::LoadDifficultyInfo's table from diffsettings.2da: GetDifficultyOption(option
/// level) is the cell of row `option` in the level's column (dmeasy, easy, normal, hardcore
/// dmplayers), 0 where the cell is empty. (The DLL checks the whole of it against CSWRules once
/// a session: "areas: rule tables... against CSWRules".)
#[test]
fn the_difficulty_options_are_diffsettings_by_option_and_level() {
    let root = Path::new(INSTALL);
    if !root.join("chitin.key").is_file() {
        return;
    }
    let res = resources(root, "001ebo");
    let two_da = ResType::from_extension("2da").expect("2da");
    let rules = TableSet::load(1, |name| res.read(name, two_da).ok().flatten());
    let tables = rules.rule_tables.as_ref().expect("the rule tables");
    let bytes = res.read("diffsettings", two_da).expect("read").expect("diffsettings.2da");
    let t = tsl_formats::twoda::TwoDA::parse(&bytes).expect("parse");
    for (level, column) in ["dmeasy", "easy", "normal", "hardcore", "dmplayers"].into_iter().enumerate() {
        for option in 0..6 {
            let cell = t.get(option, column).unwrap_or("");
            let want = if cell.is_empty() || cell == "****" { 0 } else { cell.parse::<i32>().expect("a number") as u8 };
            assert_eq!(tables.difficulty[level][option], want, "level {level} ({column}) option {option}");
        }
    }
    // dmeasy: MinPCDamagePercent 100, MaxNPCDamagePercent 25; dmplayers: MaxNPCDamagePercent 200.
    assert_eq!((tables.difficulty[0][3], tables.difficulty[0][4], tables.difficulty[4][4]), (100, 25, 200));
}

/// A fingerprint of everything LoadGIT makes, per GIT, written to the file `GIT_DIGEST` names
/// (nothing is checked without it): run before and after a change to the list loaders, diff the
/// two files. Each module's GIT is a first load, each saved GIT a load from a save.
#[test]
fn git_digest() {
    use std::hash::{Hash, Hasher};
    let Ok(out_path) = std::env::var("GIT_DIGEST") else { return };
    let root = Path::new(INSTALL);
    let Ok(tlk) = std::fs::read(root.join("dialog.tlk")) else { return };
    let talk = TalkTable::new(tlk, None);
    let digest = |git: &Git, ids: &ObjectIds| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        // Sorted lines: a HashMap's Debug order differs from run to run.
        let mut text: Vec<String> = format!("{git:#?}").lines().map(str::to_string).collect();
        text.sort();
        text.hash(&mut h);
        ids.next_object.hash(&mut h);
        format!("{:016x} {} objects", h.finish(), git.constructed.len())
    };
    let mut lines = Vec::new();
    let mut modules: Vec<String> = std::fs::read_dir(root.join("modules"))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase())
        .filter_map(|n| n.strip_suffix(".rim").or_else(|| n.strip_suffix(".mod")).map(str::to_string))
        .filter(|n| !n.ends_with("_s"))
        .collect();
    modules.sort();
    modules.dedup();
    for module in &modules {
        let res = resources(root, module);
        let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
        let Some(name) = area_name(&res) else { continue };
        let (Ok(Some(are)), Ok(Some(git))) = (res.read(&name, ResType::from_extension("are").expect("are")), res.read(&name, ResType(restype::GIT))) else { continue };
        let mut area = Area::new(INVALID);
        area.load_header(&File::new(&are).expect("ARE"), 0, &talk);
        let mut ids = ObjectIds::default();
        let out = area.load_git(&File::new(&git).expect("GIT"), false, &mut ids, &res, &talk, &rules);
        lines.push(format!("module {module}: {}", digest(&out, &ids)));
    }
    let res = resources(root, "001ebo");
    let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
    for (where_, bytes) in &saved_gits() {
        let mut ids = ObjectIds::default();
        let out = Area::new(INVALID).load_git(&File::new(bytes).expect("GIT"), true, &mut ids, &res, &talk, &rules);
        lines.push(format!("save {where_}: {}", digest(&out, &ids)));
    }
    std::fs::write(out_path, lines.join("\n")).expect("digest file");
}

#[test]
fn each_list_loader_alone_makes_one_object_per_element() {
    use tsl_world::git::List;
    let lists: [(List, &str, u32, Kind); 9] = [
        (List::Creatures, "Creature List", 4, Kind::Creature),
        (List::Items, "List", 0, Kind::Item),
        (List::Doors, "Door List", 8, Kind::Door),
        (List::Encounters, "Encounter List", 7, Kind::Encounter),
        (List::Waypoints, "WaypointList", 5, Kind::Waypoint),
        (List::Sounds, "SoundList", 6, Kind::Sound),
        (List::Placeables, "Placeable List", 9, Kind::Placeable),
        (List::Stores, "StoreList", 0xb, Kind::Store),
        (List::AreaEffects, "AreaEffectList", 0xd, Kind::AreaOfEffect),
    ];
    let root = Path::new(INSTALL);
    let Ok(tlk) = std::fs::read(root.join("dialog.tlk")) else { return };
    let talk = TalkTable::new(tlk, None);
    let res = resources(root, "001ebo");
    let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
    let mut checked = 0;
    let mut check = |where_: &str, bytes: &[u8], from_save: bool, res: &ResMan, rules: &TableSet| {
        let f = File::new(bytes).expect("GIT");
        let top = f.top_level().unwrap_or(0);
        let use_templates = f.byte(top, "UseTemplates", 0).1 != 0;
        let whole = Area::new(INVALID).load_git(&f, from_save, &mut ObjectIds::default(), res, &talk, rules);
        for (list, label, struct_id, kind) in lists {
            let elements = f.list(top, label.as_bytes()).map_or(0, |l| (0..f.list_count(&l)).filter_map(|i| f.list_element(&l, i)).filter(|&e| f.element_type(e) == struct_id).count());
            let (kept, made) = tsl_world::git::load_list(list, INVALID, &f, top, from_save, use_templates, &mut ObjectIds::default(), res, &talk, rules);
            assert_eq!(made.iter().filter(|c| c.kind == kind).count(), elements, "{where_}: {list:?}");
            assert_eq!(made.iter().filter(|c| c.kind == kind && c.kept).count(), kept.len(), "{where_}: {list:?} kept");
            // The same objects as the whole load's list, by tag and position.
            let theirs: Vec<(Vec<u8>, [u32; 3])> = match list {
                List::Creatures => whole.creatures.iter().map(|o| (o.object.tag.clone(), o.object.position)).collect(),
                List::Items => whole.items.iter().map(|o| (o.object.tag.clone(), o.object.position)).collect(),
                List::Doors => whole.doors.iter().map(|o| (o.object.tag.clone(), o.object.position)).collect(),
                List::Encounters => whole.encounters.iter().map(|o| (o.object.tag.clone(), o.object.position)).collect(),
                List::Waypoints => whole.waypoints.iter().map(|o| (o.object.tag.clone(), o.object.position)).collect(),
                List::Sounds => whole.sounds.iter().map(|o| (o.object.tag.clone(), o.object.position)).collect(),
                List::Placeables => whole.placeables.iter().map(|o| (o.object.tag.clone(), o.object.position)).collect(),
                List::Stores => whole.stores.iter().map(|o| (o.object.tag.clone(), o.object.position)).collect(),
                List::AreaEffects => whole.area_effects.iter().map(|o| (o.object.tag.clone(), o.object.position)).collect(),
            };
            let ours: Vec<(Vec<u8>, [u32; 3])> = kept.iter().map(|k| (k.tag.clone(), k.position)).collect();
            assert_eq!(ours, theirs, "{where_}: {list:?}");
            checked += elements;
        }
    };
    for (where_, bytes) in &saved_gits() {
        check(where_, bytes, true, &res, &rules);
    }
    let Ok(dir) = std::fs::read_dir(root.join("modules")) else { return };
    let mut modules: Vec<String> = dir
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase())
        .filter_map(|n| n.strip_suffix(".rim").or_else(|| n.strip_suffix(".mod")).map(str::to_string))
        .filter(|n| !n.ends_with("_s"))
        .collect();
    modules.sort();
    modules.dedup();
    for module in &modules {
        let res = resources(root, module);
        let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
        let Some(name) = area_name(&res) else { continue };
        let Ok(Some(git)) = res.read(&name, ResType(restype::GIT)) else { continue };
        check(module, &git, false, &res, &rules);
    }
    eprintln!("{checked} list elements, each made once by its list loader alone and the same objects as LoadGIT's");
}
