use std::collections::BTreeSet;
use std::path::Path;

use tsl_formats::ResType;
use tsl_formats::archive::Archive;
use tsl_resman::{Kind as Source, ResMan};
use tsl_world::area_objects_life::{self as life, Call, Record};
use tsl_world::git::restype;
use tsl_world::gff::{File, Reader, Reads};
use tsl_world::talk::TalkTable;
use tsl_world::{Area, Encounter, INVALID, ObjectId, ObjectIds, Sound, Store, TableSet};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

/// The game's sources with `module` loaded (as world/tests/git.rs: chitin.key, the module's .mod
/// or its .rim, _s.rim and _dlg.erf, override/), and the archives that are the module's own.
fn resources(root: &Path, module: &str) -> (ResMan, Vec<std::path::PathBuf>) {
    let mut res = ResMan::new(root);
    res.add("HD0:CHITIN", Source::KeyFile, 0).expect("chitin.key");
    let folder = root.join("modules");
    let find = |stem: &str, ext: &str| -> Option<std::path::PathBuf> {
        std::fs::read_dir(&folder).ok()?.flatten().map(|e| e.path()).find(|p| {
            p.file_stem().is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(stem)) && p.extension().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case(ext))
        })
    };
    let mut own = Vec::new();
    if let Some(p) = find(module, "mod") {
        res.add(&format!("MODULES:{module}"), Source::Encapsulated, 2).expect("module");
        own.push(p);
    } else {
        res.add(&format!("MODULES:{module}"), Source::Image, 0).expect("module");
        own.extend(find(module, "rim"));
        if let Some(p) = find(&format!("{module}_s"), "rim") {
            res.add(&format!("MODULES:{module}_s"), Source::Image, 0).expect("module _s");
            own.push(p);
        }
        if let Some(p) = find(&format!("{module}_dlg"), "erf") {
            res.add(&format!("MODULES:{module}_dlg"), Source::Encapsulated, 2).expect("module _dlg");
            own.push(p);
        }
    }
    res.add("OVERRIDE:", Source::Directory, 0).expect("override");
    (res, own)
}

fn modules(root: &Path) -> Vec<String> {
    let Ok(dir) = std::fs::read_dir(root.join("modules")) else { return Vec::new() };
    let mut modules: Vec<String> = dir
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase())
        .filter_map(|n| n.strip_suffix(".rim").or_else(|| n.strip_suffix(".mod")).map(str::to_string))
        .filter(|n| !n.ends_with("_s"))
        .collect();
    modules.sort();
    modules.dedup();
    modules
}

fn name16(name: &str) -> [u8; 16] {
    tsl_world::object::resref_of_text(name.as_bytes())
}

const TEMPLATE_TYPES: [u16; 3] = [restype::UTE, restype::UTS, restype::UTM];

fn check_template(res: &ResMan, name: &str, kind: u16, talk: &TalkTable, rules: &TableSet) -> Result<(), String> {
    let resref = name16(name);
    let Ok(Some(bytes)) = res.read(name, ResType(kind)) else { return Err(format!("{name}: not readable")) };
    let file = File::new(&bytes).ok_or_else(|| format!("{name}: not a GFF"))?;
    let top = file.top_level().unwrap_or(0);
    match kind {
        restype::UTS => {
            let mut resolved = Sound::new(ObjectId(1));
            let answer = life::sound_load_from_template(&mut resolved, res, &resref);
            let mut direct = Sound::new(ObjectId(1));
            let expected = direct.load(&file, top);
            if answer != expected || resolved != direct {
                return Err(format!("{name}.uts: standalone {answer} {resolved:?}, direct {expected} {direct:?}"));
            }
        }
        restype::UTM => {
            let mut resolved = Store::new(ObjectId(1));
            let answer = life::store_load_from_template(res, &resref, &mut |r, t| {
                resolved.load(r, t, talk);
            });
            let mut direct = Store::new(ObjectId(1));
            direct.load(&file, top, talk);
            if answer != 1 || resolved != direct {
                return Err(format!("{name}.utm: standalone {answer} {resolved:?}, direct {direct:?}"));
            }
        }
        _ => {
            let mut resolved = Encounter::new(ObjectId(1), rules);
            let answer = life::encounter_load_from_template(&mut resolved, res, &resref, 0, Some([1, 2, 3]), talk, rules);
            let mut direct = Encounter::new(ObjectId(1), rules);
            direct.load(&file, top, false, None, talk, rules);
            direct.load_scripts(&file, top);
            if answer != 1 || resolved != direct {
                return Err(format!("{name}.ute: standalone {answer}, direct differs"));
            }
            // The creature list is sorted highest CR first: the entry reader's second sort swaps nothing.
            let mut again = resolved.creatures.clone();
            let mut marks = vec![[0u32; 3]; again.len()];
            life::resort(&mut again, &mut marks);
            if again != resolved.creatures || marks.iter().any(|m| *m != [0; 3]) {
                return Err(format!("{name}.ute: the second sort moved something"));
            }
        }
    }
    Ok(())
}

#[test]
fn every_template_of_the_install_loads_through_the_lifted_template_loaders() {
    let root = Path::new(INSTALL);
    let Ok(tlk) = std::fs::read(root.join("dialog.tlk")) else { return };
    let talk = TalkTable::new(tlk, None);
    // chitin.key's templates, through the first module's sources (the module's own come first).
    let Ok(key) = std::fs::read(root.join("chitin.key")) else { return };
    let key = tsl_formats::key::parse(&key).expect("chitin.key");
    let mut base: BTreeSet<(String, u16)> = BTreeSet::new();
    for e in &key.entries {
        if TEMPLATE_TYPES.contains(&e.restype.0) {
            base.insert((e.resref.as_str().to_ascii_lowercase(), e.restype.0));
        }
    }
    let (mut checked, mut failures) = ([0usize; 3], Vec::new());
    let index = |kind: u16| TEMPLATE_TYPES.iter().position(|&t| t == kind).unwrap();
    let modules = modules(root);
    if let Some(first) = modules.first() {
        let (res, _) = resources(root, first);
        let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
        for (name, kind) in &base {
            match check_template(&res, name, *kind, &talk, &rules) {
                Ok(()) => checked[index(*kind)] += 1,
                Err(e) => failures.push(e),
            }
        }
    }
    // Every module's own templates through its sources.
    for module in &modules {
        let (res, own) = resources(root, module);
        let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
        let mut names: BTreeSet<(String, u16)> = BTreeSet::new();
        for path in own {
            let Ok(archive) = Archive::open(&path) else { continue };
            for e in archive.entries.iter().filter(|e| TEMPLATE_TYPES.contains(&e.restype.0)) {
                names.insert((e.resref.as_str().to_ascii_lowercase(), e.restype.0));
            }
        }
        for (name, kind) in &names {
            match check_template(&res, name, *kind, &talk, &rules) {
                Ok(()) => checked[index(*kind)] += 1,
                Err(e) => failures.push(format!("{module}: {e}")),
            }
        }
        // A template that isn't there: 0 from all three, the object untouched.
        let missing = name16("no_such_template");
        let mut s = Sound::new(ObjectId(1));
        assert_eq!(life::sound_load_from_template(&mut s, &res, &missing), 0);
        assert_eq!(s, Sound::new(ObjectId(1)));
        assert_eq!(life::store_load_from_template(&res, &missing, &mut |_, _| panic!("loaded")), 0);
        let mut e = Encounter::new(ObjectId(1), &rules);
        assert_eq!(life::encounter_load_from_template(&mut e, &res, &missing, 1, None, &talk, &rules), 0);
    }
    eprintln!("templates through the lifts: {} UTE, {} UTS, {} UTM; {} failures", checked[0], checked[1], checked[2], failures.len());
    assert!(failures.is_empty(), "{failures:#?}");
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
fn every_module_gits_sounds_stores_encounters_and_area_effects_through_flow() {
    let root = Path::new(INSTALL);
    let Ok(tlk) = std::fs::read(root.join("dialog.tlk")) else { return };
    let talk = TalkTable::new(tlk, None);
    let area_id = ObjectId(0x7f00_1000);
    let (mut gits, mut sounds, mut stores, mut encounters, mut effects) = (0, 0, 0, 0, 0);
    for module in modules(root) {
        let (res, _) = resources(root, &module);
        let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
        let Some(name) = area_name(&res) else { continue };
        let Ok(Some(git)) = res.read(&name, ResType(restype::GIT)) else { continue };
        let file = File::new(&git).expect("GIT");
        let mut ids = ObjectIds::default();
        let out = Area::new(area_id).load_git(&file, false, &mut ids, &res, &talk, &rules);
        gits += 1;
        // Sounds: LoadSounds' loop made again call by call (the template, GeneratedType, the
        // position, AddToArea(area, 1) with a Record), against LoadGIT's: the same sounds, in the area.
        let mut made = Vec::new();
        if let Some(l) = file.list(0, b"SoundList") {
            for i in 0..file.list_count(&l) {
                let Some(e) = file.list_element(&l, i) else { continue };
                if file.element_type(e) != tsl_module::lists::struct_id::SOUND {
                    continue;
                }
                let id = out.sounds.get(made.len()).map_or(INVALID, |s| s.object.id);
                let mut again = Sound::new(id);
                if life::sound_load_from_template(&mut again, &res, &file.resref(e, b"TemplateResRef", [0; 16]).1) == 0 {
                    continue;
                }
                again.generated_type = file.dword(e, "GeneratedType", 0).1 as u8;
                again.object.set_position(["XPosition", "YPosition", "ZPosition"].map(|k| file.float(e, k, 0).1), false);
                let mut r = Record::default();
                life::sound_add_to_area(&mut again.object, &mut r, Some(area_id), 1).expect("a module");
                assert_eq!(r.calls, [Call::Area, Call::SetArea(None), Call::SetArea(Some(area_id)), Call::AreaAdds(area_id, 1), Call::Module, Call::ModuleFilesTag]);
                made.push(again);
            }
        }
        assert_eq!(made, out.sounds, "{module}: the sounds");
        sounds += made.len();
        // Stores: in the area at the GIT's position (through fld / fstp).
        for (i, s) in out.stores.iter().enumerate() {
            assert_eq!(s.object.area, area_id, "{module}: store {i}");
            let e = file.list(0, b"StoreList").and_then(|l| file.list_element(&l, i as u32)).expect("store entry");
            let at = ["XPosition", "YPosition", "ZPosition"].map(|k| file.float(e, k, 0).1);
            assert_eq!(s.object.position, at.map(life::x87), "{module}: store {i}");
            assert_eq!((s.bonus_mark_up, s.bonus_mark_down), (0, 0), "{module}: store {i}");
            stores += 1;
        }
        // Encounters: constructed active (SpawnIfAppropriate(1)), their creature lists sorted.
        for (i, e) in out.encounters.iter().enumerate() {
            let mut list = e.creatures.clone();
            let mut marks = vec![[0u32; 3]; list.len()];
            life::resort(&mut list, &mut marks);
            assert_eq!(list, e.creatures, "{module}: encounter {i}");
            assert_eq!(e.object.area, area_id, "{module}: encounter {i}");
            encounters += 1;
        }
        // No GIT of the install has an area of effect.
        effects += out.area_effects.len();
    }
    eprintln!("{gits} module GITs: {sounds} sounds and {stores} stores made again through the lifts, {encounters} encounters sorted, {effects} areas of effect");
    assert_eq!(effects, 0);
}

#[test]
fn the_store_and_encounter_constructors_through_a_record() {
    let mut r = Record::default();
    let s = life::construct_store(&mut r, ObjectId(4));
    assert_eq!((r.calls.clone(), s), (vec![Call::AiAdd], Store::new(ObjectId(4))));
    let mut r = Record::default();
    let (e, _) = life::construct_encounter(&mut r, ObjectId(5), &tsl_world::NoRules);
    assert_eq!(e, Encounter::new(ObjectId(5), &tsl_world::NoRules));
    assert_eq!(e.last_entered, INVALID.0);
}
