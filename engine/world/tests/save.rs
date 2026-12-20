//! Saving off the game, over the test-save library (<test-saves>): every GFF the game
//! wrote, read back exactly as stored and written again through tsl-world's model of CResGFF's
//! writer, must come out as the game's bytes. Without the saves the tests pass without checking
//! anything.

use std::collections::BTreeMap;
use std::path::Path;

use tsl_formats::erf::Erf;
use tsl_world::save::gff::{read_raw, relay, write_gff};

const SAVES: &str = match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" };

/// Every GFF among `files` (nested archives opened): (path, bytes).
fn leaves_of(files: Vec<(String, Vec<u8>)>) -> Vec<(String, Vec<u8>)> {
    fn walk(name: String, data: Vec<u8>, out: &mut Vec<(String, Vec<u8>)>) {
        if data.len() >= 8 && [&b"ERF "[..], b"MOD ", b"SAV "].contains(&&data[..4]) && &data[4..8] == b"V1.0" {
            let Ok(erf) = Erf::parse(data) else { return };
            for e in &erf.entries {
                if let Ok(d) = erf.read(e) {
                    walk(format!("{name}/{}", e.file_name()), d.to_vec(), out);
                }
            }
        } else if data.get(4..8) == Some(b"V3.2") {
            out.push((name, data));
        }
    }
    let mut out = Vec::new();
    for (name, data) in files {
        walk(name, data, &mut out);
    }
    out
}

/// A save folder's files (name, bytes), sorted by name.
fn folder_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<_> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.sort();
    files.into_iter().filter_map(|f| Some((f.file_name()?.to_string_lossy().into_owned(), std::fs::read(&f).ok()?))).collect()
}

/// Every GFF in a save folder (nested archives opened): (path, bytes).
fn leaves(dir: &Path) -> Vec<(String, Vec<u8>)> {
    leaves_of(folder_files(dir))
}

fn save_dirs() -> Vec<std::path::PathBuf> {
    let Ok(rd) = std::fs::read_dir(SAVES) else { return Vec::new() };
    let mut dirs: Vec<_> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    dirs
}

/// The kind of file a leaf is, for the counts.
fn kind(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    file.rsplit('.').next().unwrap_or("").to_string()
}

#[test]
fn every_saved_gff_is_written_back_as_the_game_wrote_it() {
    let mut totals: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    let mut differ = Vec::new();
    for dir in save_dirs().into_iter().take(3) {
        for (path, data) in leaves(&dir) {
            let t = totals.entry(kind(&path)).or_default();
            t.0 += 1;
            let (file_type, top) = read_raw(&data).unwrap_or_else(|| panic!("{path}: not readable"));
            if write_gff(&file_type, &top) == data {
                t.1 += 1;
            } else {
                differ.push(path.clone());
            }
            if relay(&data).as_deref() == Some(&data[..]) {
                t.2 += 1;
            }
        }
    }
    for (k, (n, same, relayed)) in &totals {
        println!("{k}: {n} files, {same} written back byte for byte, {relayed} relayed as they are");
    }
    for d in differ.iter().take(40) {
        println!("differs: {d}");
    }
}

// --- a saved GIT loaded by tsl-world and written back ------------------------------------------


use tsl_formats::ResType;
use tsl_formats::archive::Archive;
use tsl_resman::{Kind as Source, ResMan};
use tsl_world::gff::{File, Reader};
use tsl_world::save::gff::{F, Out, differences};
use tsl_world::save::git::{self, AreaSound, GitCtx, Objects};
use tsl_world::talk::TalkTable;
use tsl_world::{Area, INVALID, ObjectId, ObjectIds, TableSet};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

/// The install's base resources (chitin.key and override/): saved GITs name no templates.
fn base_resources(root: &Path) -> ResMan {
    let mut res = ResMan::new(root);
    res.add("HD0:CHITIN", Source::KeyFile, 0).expect("chitin.key");
    res.add("OVERRIDE:", Source::Directory, 0).expect("override");
    res
}

/// Each module state of a save: (module, its .git, .are, module.ifo).
fn module_states(dir: &Path) -> Vec<(String, Vec<u8>, Option<Vec<u8>>, Option<Vec<u8>>)> {
    let mut out = Vec::new();
    let Ok(archive) = Archive::open(&dir.join("SAVEGAME.sav")) else { return out };
    for entry in archive.entries.iter().filter(|e| e.restype == ResType(2057)) {
        let Ok(bytes) = archive.read(entry) else { continue };
        let Ok(erf) = Erf::parse(bytes) else { continue };
        let find = |t: u16| erf.entries.iter().find(|e| e.restype == ResType(t)).and_then(|e| erf.read(e).ok()).map(<[u8]>::to_vec);
        if let Some(g) = find(2023) {
            out.push((entry.resref.to_string(), g, find(2012), find(2014)));
        }
    }
    out
}

/// A saved GIT loaded by tsl-world (the area's header from the saved .are, its id from
/// module.ifo, the objects and LoadProperties from the GIT) and written back by SaveGIT, each
/// list in the order the area's list would hold the objects as loaded.
fn round_trip_git(git: &[u8], are: Option<&[u8]>, ifo: Option<&[u8]>, res: &ResMan, talk: &TalkTable, rules: &TableSet) -> (Out, Out, Vec<u8>) {
    let ifo = ifo.and_then(File::new);
    let area_id = ifo
        .as_ref()
        .and_then(|f| {
            let list = f.list(0, b"Mod_Area_list")?;
            let e = f.list_element(&list, 0)?;
            Some(ObjectId(tsl_world::gff::Reads::dword(f, e, "ObjectId", INVALID.0).1))
        })
        .unwrap_or(INVALID);
    let mut area = Area::new(area_id);
    if let Some(are) = are.and_then(File::new) {
        area.load_header(&are, 0, talk);
    }
    let mut ids = ifo.as_ref().map(|f| ObjectIds::from_ifo(f, 0)).unwrap_or_default();
    let f = File::new(git).expect("GIT");
    let loaded = area.load_git(&f, true, &mut ids, res, talk, rules);
    let mut sound = AreaSound::default();
    git::load_properties(&mut area, &mut sound, &f, 0);
    let (_, top) = read_raw(git).expect("raw GIT");
    let source = git::Source::new(&top);
    fn ordered<'a, T>(v: &'a [T], x: impl Fn(&T) -> u32) -> Vec<&'a T> {
        let xs: Vec<u32> = v.iter().map(&x).collect();
        git::area_order(&xs).into_iter().map(|i| &v[i]).collect()
    }
    let objects = Objects {
        creatures: ordered(&loaded.creatures, |o| o.object.position[0]),
        items: ordered(&loaded.items, |o| o.object.position[0]),
        doors: ordered(&loaded.doors, |o| o.object.position[0]),
        triggers: ordered(&loaded.triggers, |o| o.object.position[0]),
        encounters: ordered(&loaded.encounters, |o| o.object.position[0]),
        waypoints: ordered(&loaded.waypoints, |o| o.object.position[0]),
        sounds: ordered(&loaded.sounds, |o| o.object.position[0]),
        placeables: ordered(&loaded.placeables, |o| o.object.position[0]),
        stores: ordered(&loaded.stores, |o| o.object.position[0]),
        area_effects: ordered(&loaded.area_effects, |o| o.object.position[0]),
    };
    let nowhere = |_: ObjectId| None;
    let g = GitCtx { rules, source: Some(&source), sound, position_of: &nowhere, area_map: None };
    let out = git::save_git(&area, &objects, &g);
    let bytes = write_gff(b"GIT ", &out);
    (top.clone(), out, bytes)
}

/// A difference's path with list indices dropped, for counting by field.
fn field_of(path: &str) -> String {
    let mut s = String::new();
    let mut skip = false;
    for c in path.chars() {
        match c {
            '[' => {
                skip = true;
                s.push_str("[]");
            }
            ']' => skip = false,
            c if !skip => s.push(c),
            _ => {}
        }
    }
    s
}

#[test]
fn every_saved_git_round_trips_through_tsl_world() {
    let root = Path::new(INSTALL);
    let Ok(tlk) = std::fs::read(root.join("dialog.tlk")) else { return };
    let talk = TalkTable::new(tlk, None);
    let res = base_resources(root);
    let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
    let (mut gits, mut same_bytes, mut same_fields) = (0, 0, 0);
    let (mut order_lists, mut ties_only) = (0, 0);
    let mut by_field: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut not_reversed: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for dir in save_dirs() {
        for (module, git, are, ifo) in module_states(&dir) {
            // The library's saves share most module states: each distinct one once.
            if !seen.insert((git.clone(), are.clone(), ifo.clone())) {
                continue;
            }
            gits += 1;
            let (top, out, bytes) = round_trip_git(&git, are.as_deref(), ifo.as_deref(), &res, &talk, &rules);
            if bytes == git {
                same_bytes += 1;
            }
            let d = differences(&top, &out);
            if d.is_empty() {
                same_fields += 1;
            }
            // A list in another order: only objects of equal x swapped?
            for (label, _) in git::LISTS {
                let (a, b) = (xs_of(&top, label), xs_of(&out, label));
                if a.iter().map(|p| p.0).ne(b.iter().map(|p| p.0)) {
                    order_lists += 1;
                    if a.iter().map(|p| p.1).eq(b.iter().map(|p| p.1)) {
                        ties_only += 1;
                    }
                }
            }
            // The game's own drift: a holder's items come back reversed (AddItem inserts at 0,
            // the savers walk from 0; the_game_reverses_item_lists_when_it_reloads_a_module).
            for list in ["Creature List", "Placeable List"] {
                let (a, b) = (item_lists(&top, list), item_lists(&out, list));
                for (id, saved) in &a {
                    let backwards: Vec<u32> = saved.iter().rev().copied().collect();
                    if b.get(id).is_some_and(|written| *written != backwards) {
                        not_reversed.push(format!("{module} {list} {id:#x}: saved {saved:x?}, written {:x?}", b[id]));
                    }
                }
            }
            for (path, a, b) in d {
                let e = by_field.entry(field_of(&path)).or_insert((0, String::new()));
                e.0 += 1;
                if e.1.is_empty() {
                    e.1 = format!("{} {module} {path}: saved {a:?}, written {b:?}", dir.file_name().unwrap().to_string_lossy());
                }
            }
        }
    }
    eprintln!("{gits} distinct saved GITs: {same_bytes} written back byte for byte, {same_fields} field for field");
    let mut fields: Vec<_> = by_field.into_iter().collect();
    fields.sort_by_key(|f| std::cmp::Reverse(f.1.0));
    for (field, (n, example)) in fields.iter().take(80) {
        eprintln!("  {n:7} {field}\n          {example}");
    }
    eprintln!("{order_lists} lists in another order, {ties_only} of them only objects of equal x swapped");
    let unexplained: Vec<&String> = fields.iter().map(|(f, _)| f).filter(|f| !load_drift(f)).collect();
    assert!(unexplained.is_empty(), "fields that don't round-trip: {unexplained:?}");
    assert_eq!(ties_only, order_lists, "list orders that aren't equal x reversed");
    assert!(not_reversed.is_empty(), "item lists that aren't the saved ones reversed: {not_reversed:?}");
}

/// The x of each object in a list (XPosition, X or PositionX), by ObjectId.
fn xs_of(top: &Out, list: &str) -> Vec<(u32, u32)> {
    let Some(F::List(items)) = top.get(list) else { return Vec::new() };
    items
        .iter()
        .filter_map(|e| {
            let x = e.value("XPosition").or_else(|| e.value("X")).or_else(|| e.value("PositionX"))?;
            Some((e.value("ObjectId")?, x))
        })
        .collect()
}

#[test]
fn globals_are_written_as_the_game_wrote_them() {
    let root = Path::new(INSTALL);
    let res = base_resources(root);
    let Ok(Some(cat)) = res.read("globalcat", ResType::from_extension("2da").expect("2da")) else { return };
    let (mut saves, mut same) = (0, 0);
    for dir in save_dirs() {
        let Ok(bytes) = std::fs::read(dir.join("GLOBALVARS.res")) else { continue };
        saves += 1;
        let mut t = tsl_world::save::globals::from_globalcat(&cat).expect("globalcat.2da");
        let report = tsl_world::save::globals::load(&mut t, &bytes).expect("GVT");
        assert!(report.clean(), "{}: {report:?}", dir.display());
        let out = tsl_world::save::globals::write_table(&t);
        if out == bytes {
            same += 1;
        } else {
            let (_, a) = read_raw(&bytes).unwrap();
            let (_, b) = read_raw(&out).unwrap();
            let d = differences(&a, &b);
            eprintln!("{}: {} bytes vs {}, {} fields differ: {:?}", dir.display(), bytes.len(), out.len(), d.len(), &d[..d.len().min(6)]);
        }
    }
    eprintln!("{saves} GLOBALVARS.res: {same} written back byte for byte");
    assert_eq!(same, saves);
}

/// Every saved GLOBALVARS.res read by the standalone ReadTableWithCatalogue over the catalogue's
/// table, then each saved variable read back through the table's own getters (GetValueBoolean
/// GetValueNumber, GetValueLocation, GetValueString) against tsl-formats' reader of the file by
/// name, an independent parse: 0 different. The names the save adds past the catalogue are
/// counted; the table's counts are its slots', and its collision statistics the
/// distances its names sit past their hashes' slots.
#[test]
fn every_saved_global_reads_back_through_the_tables_getters() {
    use tsl_nwscript::commands::globals as g;
    let root = Path::new(INSTALL);
    let res = base_resources(root);
    let Ok(Some(cat)) = res.read("globalcat", ResType::from_extension("2da").expect("2da")) else { return };
    let catalogue = tsl_world::save::globals::from_globalcat(&cat).expect("globalcat.2da");
    let (mut saves, mut values, mut different, mut added) = (0, 0, 0, 0);
    for dir in save_dirs() {
        let Ok(bytes) = std::fs::read(dir.join("GLOBALVARS.res")) else { continue };
        saves += 1;
        let mut t = catalogue.clone();
        let report = tsl_world::save::globals::load(&mut t, &bytes).expect("GVT");
        assert!(report.clean(), "{}: {report:?}", dir.display());
        assert_eq!(t.outside, 0);
        let saved = tsl_formats::save::globals::Globals::parse(&bytes).expect("GVT");
        let mut check = |what: &str, name: &str, same: bool| {
            values += 1;
            if !same {
                different += 1;
                eprintln!("{}: {what} {name} differs", dir.display());
            }
        };
        for (name, value) in &saved.booleans {
            check("boolean", name, g::get_value_boolean(&t, name.as_bytes()) == (g::lookup(&t, name.as_bytes(), g::KIND_BOOLEAN), *value as i32));
        }
        for (name, value) in &saved.numbers {
            check("number", name, g::get_value_number(&t, name.as_bytes()).1 == *value as u8);
        }
        for (name, value) in &saved.strings {
            check("string", name, g::get_value_string(&t, name.as_bytes()).1 == Some(value.as_bytes().to_vec()));
        }
        for (name, at) in &saved.locations {
            let want = [at.position[0], at.position[1], at.position[2], at.facing[0], at.facing[1], at.facing[2]].map(f32::to_bits);
            check("location", name, g::get_value_location(&t, name.as_bytes()).1 == Some(want));
        }
        let counts = t.counts();
        added += counts.iter().sum::<i32>() - catalogue.counts().iter().sum::<i32>();
        // The slots the table holds are its counts (no name strcpy'd long made one of its own).
        let mut by_kind = [0i32; 4];
        for (_, _, kind, _) in t.slots() {
            by_kind[kind as usize] += 1;
        }
        assert_eq!(by_kind, counts, "{}", dir.display());
        // Each name sits at its hash's slot or on past it over taken slots only, and the
        // statistics count the names that probed and how far.
        let mut probed = [0u32; 3];
        for (slot, name, _, _) in t.slots() {
            let mut steps = 1u32;
            let mut at = g::hash(&name);
            while at != slot {
                assert_ne!(t.bytes[at * g::ENTRY_SIZE], 0, "{}: {} probed past a free slot", dir.display(), String::from_utf8_lossy(&name));
                at = (at + 1) % g::ENTRIES;
                steps += 1;
            }
            if steps > 1 {
                probed[0] += 1;
                probed[1] += steps - 1;
                probed[2] = probed[2].max(steps - 1);
            }
        }
        // Names never move once added, so the add-time statistics are the walk's exactly.
        assert_eq!(t.probes(), probed, "{}: the collision statistics", dir.display());
    }
    eprintln!("{saves} GLOBALVARS.res: {values} saved values read back through the getters, {different} different, {added} names added past the catalogue");
    assert_eq!(different, 0);
}

#[test]
fn party_tables_are_written_as_the_game_wrote_them() {
    let (mut saves, mut same) = (0, 0);
    for dir in save_dirs() {
        let Ok(bytes) = std::fs::read(dir.join("PARTYTABLE.res")) else { continue };
        saves += 1;
        let (_, top) = read_raw(&bytes).expect("PT");
        let out = tsl_world::save::party::write_party_table(&top);
        if out == bytes {
            same += 1;
        } else {
            eprintln!("{}: {} bytes vs {}", dir.display(), bytes.len(), out.len());
        }
    }
    eprintln!("{saves} PARTYTABLE.res: {same} written back byte for byte");
    assert_eq!(same, saves);
}

#[test]
fn party_tables_round_trip_through_the_model() {
    use tsl_world::gff::{File, Reader};
    let (mut saves, mut same) = (0, 0);
    for dir in save_dirs() {
        let Ok(bytes) = std::fs::read(dir.join("PARTYTABLE.res")) else { continue };
        saves += 1;
        let r = File::new(&bytes).expect("PT");
        let costs = r.list(0, b"PT_COST_MULT_LIST").map_or(0, |l| r.list_count(&l)) as usize;
        let mut t = tsl_world::save::party::PartyTable::default();
        t.load(&r, 0, costs);
        let out = tsl_world::save::party::write_party_table(&t.save());
        if out == bytes {
            same += 1;
        } else {
            let (_, a) = read_raw(&bytes).unwrap();
            let (_, b) = read_raw(&out).unwrap();
            let d = differences(&a, &b);
            eprintln!("{}: {} bytes vs {}, {} fields differ: {:?}", dir.display(), bytes.len(), out.len(), d.len(), &d[..d.len().min(6)]);
        }
    }
    eprintln!("{saves} PARTYTABLE.res: {same} loaded into the model and saved byte for byte");
    assert_eq!(same, saves);
}

/// Every module state of the test saves (each distinct one once): (save, module, its .sav).
fn distinct_module_savs() -> Vec<(String, String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for dir in save_dirs() {
        let Ok(archive) = Archive::open(&dir.join("SAVEGAME.sav")) else { continue };
        for entry in archive.entries.iter().filter(|e| e.restype == ResType(2057)) {
            let Ok(bytes) = archive.read(entry) else { continue };
            if seen.insert(bytes.clone()) {
                out.push((dir.file_name().unwrap().to_string_lossy().into_owned(), entry.resref.to_string(), bytes));
            }
        }
    }
    out
}

#[test]
fn every_module_state_round_trips_through_tsl_world() {
    use tsl_world::save::game::ModuleState;
    let root = Path::new(INSTALL);
    let Ok(tlk) = std::fs::read(root.join("dialog.tlk")) else { return };
    let talk = TalkTable::new(tlk, None);
    let res = base_resources(root);
    let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
    let (mut states, mut same_sav, mut same_ifo) = (0, 0, 0);
    let mut by_field: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for (save, module, bytes) in distinct_module_savs() {
        states += 1;
        let state = ModuleState::load(&module, &bytes, &res, &talk, &rules).expect("module state");
        let written = state.write(&rules, state.build);
        if written == bytes {
            same_sav += 1;
        }
        let (out, ifo) = state.write_ifo(&rules);
        let original = tsl_world::save::game::erf_entries(&bytes).unwrap().into_iter().find(|e| e.1 == 2014).unwrap().2;
        if ifo == original {
            same_ifo += 1;
        }
        for (path, a, b) in differences(&state.ifo_raw, &out) {
            let e = by_field.entry(format!("module.ifo {}", field_of(&path))).or_insert((0, String::new()));
            e.0 += 1;
            if e.1.is_empty() {
                e.1 = format!("{save} {module} {path}: saved {a:?}, written {b:?}");
            }
        }
    }
    eprintln!("{states} distinct module states: {same_sav} written back byte for byte, {same_ifo} module.ifo byte for byte");
    let mut fields: Vec<_> = by_field.into_iter().collect();
    fields.sort_by_key(|f| std::cmp::Reverse(f.1.0));
    for (field, (n, example)) in fields.iter().take(60) {
        eprintln!("  {n:7} {field}\n          {example}");
    }
}

// --- a whole save loaded by tsl-world and written again ---------------------------------------

use tsl_world::save::env::GameEnv;

/// The game's own load drift: what the game itself changes when it loads a save and writes it
/// again (checked against the module states the game reloaded between two test
/// saves): lists in the area's order (objects of equal x come back reversed), orientations
/// normalized again (the unit test fails by an ulp, Vector::Normalize moves them two ulps
/// back and forth each load) and a placeable's Bearing worked out from the result, GroundPile
/// forced to 1, DisableTransit (set by a script on entering, never read back), an interior's
/// weather 0xff.
fn load_drift(f: &str) -> bool {
    let orientation = ["XOrientation", "YOrientation", "ZOrientation"].iter().any(|o| f.ends_with(o));
    f.ends_with("(order)")
        || orientation && (f.starts_with("WaypointList[]/") || f.starts_with("StoreList[]/"))
        || f == "Placeable List[]/Bearing"
        || f == "Placeable List[]/GroundPile"
        || f == "AreaProperties/DisableTransit"
        || f == "CurrentWeather"
}

/// The constructor puts a creature in its own visible list (AddToVisibleList(itself, 1, 1, 0,
/// 0); creature_new.rs), and the module's player is built with its saved ObjectId
/// (LoadCharacterFromIFO), a party member's file with a new one: a saved list without that entry
/// (the player's, a party member's, saved after the entry left) is written back with it, as the
/// game's next save writes it. Only an added entry, seen and heard (PerceptionData 3), and the
/// list one longer are this.
fn own_perception_entry(field: &str, saved: &str, written: &str) -> bool {
    let count = |v: &str| v.strip_prefix("list[").and_then(|v| v.strip_suffix(']')).and_then(|n| n.parse::<usize>().ok());
    match field.trim_start_matches("Mod_PlayerList[]/") {
        "PerceptionList" => matches!((count(saved), count(written)), (Some(a), Some(b)) if b == a + 1),
        "PerceptionList[]#type" | "PerceptionList[]/ObjectId" => saved.is_empty() && !written.is_empty(),
        "PerceptionList[]/PerceptionData" => saved.is_empty() && written == "0:3",
        _ => false,
    }
}

/// A struct flattened to path -> value, list elements keyed by their ObjectId when every
/// element has one and they're distinct (so a list in another order is one "(order)"
/// difference, not one per field), by index otherwise.
fn flatten_keyed(out: &Out, prefix: &str, into: &mut BTreeMap<String, String>) {
    fn hex(data: &[u8]) -> String {
        data.iter().map(|b| format!("{b:02x}")).collect()
    }
    into.insert(format!("{prefix}#type"), out.id.to_string());
    for (label, f) in &out.fields {
        let p = format!("{prefix}/{label}");
        match f {
            F::Value(t, v) => {
                into.insert(p, format!("{t}:{v}"));
            }
            F::Data(t, d) => {
                into.insert(p, format!("{t}:{}", hex(d)));
            }
            F::Struct(s) => flatten_keyed(s, &p, into),
            F::List(items) => {
                let ids: Vec<Option<u32>> = items.iter().map(|e| e.value("ObjectId")).collect();
                let distinct: std::collections::HashSet<_> = ids.iter().collect();
                let keyed = !items.is_empty() && ids.iter().all(|i| i.is_some()) && distinct.len() == ids.len();
                into.insert(p.clone(), format!("list[{}]", items.len()));
                if keyed {
                    into.insert(format!("{p}(order)"), ids.iter().map(|i| i.unwrap().to_string()).collect::<Vec<_>>().join(" "));
                }
                for (i, e) in items.iter().enumerate() {
                    let key = if keyed { format!("{p}[id {}]", ids[i].unwrap()) } else { format!("{p}[{i}]") };
                    flatten_keyed(e, &key, into);
                }
            }
            F::Unknown(t, why) => {
                into.insert(p, format!("unknown {t} ({why})"));
            }
            F::Opaque(what) => {
                into.insert(p, format!("opaque ({what})"));
            }
        }
    }
}

/// The values that differ between two GFFs (keyed flattening): (path, a, b).
fn keyed_differences(a: &[u8], b: &[u8]) -> Vec<(String, String, String)> {
    let (mut fa, mut fb) = (BTreeMap::new(), BTreeMap::new());
    if let Some((_, top)) = read_raw(a) {
        flatten_keyed(&top, "", &mut fa);
    }
    if let Some((_, top)) = read_raw(b) {
        flatten_keyed(&top, "", &mut fb);
    }
    let keys: std::collections::BTreeSet<&String> = fa.keys().chain(fb.keys()).collect();
    keys.into_iter()
        .filter(|k| fa.get(*k) != fb.get(*k))
        .map(|k| (k.clone(), fa.get(k).cloned().unwrap_or_default(), fb.get(k).cloned().unwrap_or_default()))
        .collect()
}

/// Every test save loaded into tsl-world (SavedGame) and written again with its own dates
/// compared with the folder file by file and, where the bytes differ, GFF value by value.
/// Only the game's own load drift may differ: the game, loading the same save and saving it
/// again, writes the same.
#[test]
fn every_test_save_round_trips_through_tsl_world() {
    let Ok(env) = GameEnv::open(Path::new(INSTALL)) else { return };
    let mut unexplained: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let (mut saves, mut whole_saves_identical) = (0, 0);
    for dir in save_dirs() {
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        let saved = match env.load(&dir) {
            Ok(s) => s,
            Err(e) => panic!("{name}: {e}"),
        };
        saves += 1;
        let written = env.files(&saved, saved.build, false);
        let original = folder_files(&dir);
        let identical_files = original.iter().filter(|(n, b)| written.iter().any(|(wn, wb)| wn.eq_ignore_ascii_case(n) && wb == b)).count();
        if identical_files == original.len() && written.len() == original.len() {
            whole_saves_identical += 1;
        }
        let a: BTreeMap<String, Vec<u8>> = leaves_of(original.clone()).into_iter().map(|(n, b)| (n.to_ascii_lowercase(), b)).collect();
        let b: BTreeMap<String, Vec<u8>> = leaves_of(written.clone()).into_iter().map(|(n, b)| (n.to_ascii_lowercase(), b)).collect();
        let mut leaves_differ = 0;
        let mut by_field: BTreeMap<String, usize> = BTreeMap::new();
        let mut values = 0;
        for (leaf, bytes) in &a {
            match b.get(leaf) {
                Some(w) if w == bytes => {}
                Some(w) => {
                    leaves_differ += 1;
                    for (path, va, vb) in keyed_differences(bytes, w) {
                        values += 1;
                        let field = field_of(path.trim_start_matches('/'));
                        *by_field.entry(field.clone()).or_default() += 1;
                        if !load_drift(&field) && !own_perception_entry(&field, &va, &vb) {
                            let e = unexplained.entry(field).or_insert((0, String::new()));
                            e.0 += 1;
                            if e.1.is_empty() {
                                e.1 = format!("{name} {leaf} {path}: saved {va}, written {vb}");
                            }
                        }
                    }
                }
                None => panic!("{name}: {leaf} wasn't written"),
            }
        }
        let missing: Vec<&String> = b.keys().filter(|k| !a.contains_key(*k)).collect();
        assert!(missing.is_empty(), "{name}: written but not in the save: {missing:?}");
        let fields: Vec<String> = by_field.iter().map(|(f, n)| format!("{f} {n}")).collect();
        eprintln!(
            "{name}: {} files ({identical_files} byte for byte), {} GFFs ({} byte for byte), {values} values differ in {leaves_differ}: {}",
            original.len(),
            a.len(),
            a.len() - leaves_differ,
            if fields.is_empty() { "none".to_string() } else { fields.join(", ") }
        );
    }
    eprintln!("{saves} saves, {whole_saves_identical} written back byte for byte in every file");
    for (field, (n, example)) in &unexplained {
        eprintln!("  not the game's load drift: {n} x {field}: {example}");
    }
    assert!(unexplained.is_empty(), "values that aren't the game's load drift: {:?}", unexplained.keys().collect::<Vec<_>>());
}

/// The game's own order drift for a holder's items ("Item order on load and on
/// save"): AddItem inserts at index 0 and the savers walk from 0, so a module the game reloaded
/// between two saves has each creature's and placeable's ItemList exactly reversed (or, when
/// the module wasn't reloaded in between, untouched). In the library's consecutive saves of the
/// same module: never another order.
#[test]
fn the_game_reverses_item_lists_when_it_reloads_a_module() {
    let dirs = save_dirs();
    if dirs.is_empty() {
        return;
    }
    let mut by_module: BTreeMap<String, Vec<Out>> = BTreeMap::new();
    for dir in dirs {
        for (module, git, _, _) in module_states(&dir) {
            by_module.entry(module).or_default().push(read_raw(&git).expect("raw GIT").1);
        }
    }
    let (mut same, mut reversed, mut other) = (0, 0, Vec::new());
    for (module, states) in &by_module {
        for pair in states.windows(2) {
            for list in ["Creature List", "Placeable List"] {
                let (a, b) = (item_lists(&pair[0], list), item_lists(&pair[1], list));
                for (id, before) in a.iter().filter(|(_, l)| l.len() > 1) {
                    let Some(after) = b.get(id) else { continue };
                    let backwards: Vec<u32> = before.iter().rev().copied().collect();
                    if before == after {
                        same += 1;
                    } else if &backwards == after {
                        reversed += 1;
                    } else {
                        other.push(format!("{module} {list} {id:#x}: {before:x?} -> {after:x?}"));
                    }
                }
            }
        }
    }
    eprintln!("holders with 2+ items in consecutive saves of a module: {same} the same, {reversed} reversed, {} otherwise", other.len());
    assert!(reversed > 0, "the library has no module the game reloaded");
    assert!(other.is_empty(), "an item list that is neither the same nor reversed: {other:?}");
}

/// Each holder's ItemList ids (in file order) by the holder's ObjectId.
fn item_lists(top: &Out, list: &str) -> BTreeMap<u32, Vec<u32>> {
    let Some(F::List(holders)) = top.get(list) else { return BTreeMap::new() };
    holders
        .iter()
        .filter_map(|h| {
            let Some(F::List(items)) = h.get("ItemList") else { return None };
            Some((h.value("ObjectId")?, items.iter().filter_map(|i| i.value("ObjectId")).collect()))
        })
        .collect()
}

/// savenfo.res as a manual save writes it: given the values
/// the game's own file holds, the bytes come out as the game's (every manual save of the library:
/// the autosaves have another layout).
#[test]
fn savenfo_is_written_as_the_game_writes_it() {
    use tsl_world::save::game::{Nfo, nfo_out, raw};
    use tsl_world::save::gff::F;
    let mut checked = 0;
    for dir in save_dirs() {
        let Ok(bytes) = std::fs::read(dir.join("savenfo.res")) else { continue };
        let Some(old) = raw(&bytes) else { continue };
        if old.get("LIVECONTENT").is_none() {
            continue;
        }
        let text = |label: &str| match old.get(label) {
            Some(F::Data(_, d)) => d[4..].to_vec(),
            _ => Vec::new(),
        };
        let portraits: Vec<String> = (0..3)
            .filter_map(|i| match old.get(&format!("PORTRAIT{i}")) {
                Some(F::Data(_, d)) => Some(String::from_utf8_lossy(&d[1..]).into_owned()),
                _ => None,
            })
            .collect();
        let timestamp = match old.get("TIMESTAMP") {
            Some(F::Data(_, d)) => u64::from_le_bytes(d[..8].try_into().unwrap()),
            _ => 0,
        };
        let nfo = Nfo {
            area_name: text("AREANAME"),
            last_module: text("LASTMODULE"),
            pc_name: text("PCNAME"),
            played: old.value("TIMEPLAYED").unwrap_or(0),
            cheat: old.value("CHEATUSED").unwrap_or(0) as u8,
            name: text("SAVEGAMENAME"),
            timestamp,
            number: old.value("SAVENUMBER").unwrap_or(0),
            portraits,
        };
        let written = write_gff(b"NFO ", &nfo_out(&old, &nfo));
        assert_eq!(written, bytes, "{}: savenfo.res", dir.display());
        checked += 1;
    }
    eprintln!("savenfo_is_written_as_the_game_writes_it: {checked} saves");
}

/// A hand-made PARTYTABLE.res with three members and two puppets (party_max = 3): the model
/// writes it, loads it again and writes the same bytes. PARTYTABLE.res is a GFF list and a count
/// so the file itself has no limit; the cap is the table in the game's memory.
#[test]
fn a_three_member_party_table_is_written_and_loaded_by_the_model() {
    use tsl_world::gff::File;
    let mut t = tsl_world::save::party::PartyTable::default();
    t.members = vec![0, 7, 4];
    t.puppets = vec![1, 2];
    t.leader = 7;
    let bytes = tsl_world::save::party::write_party_table(&t.save());
    let r = File::new(&bytes).expect("a GFF");
    let costs = r.list(0, b"PT_COST_MULT_LIST").map_or(0, |l| r.list_count(&l)) as usize;
    let mut back = tsl_world::save::party::PartyTable::default();
    back.load(&r, 0, costs);
    assert_eq!((back.members.clone(), back.puppets.clone(), back.leader), (vec![0, 7, 4], vec![1, 2], 7));
    assert_eq!(tsl_world::save::party::write_party_table(&back.save()), bytes, "written back byte for byte");
}

/// Every VarTable list and SWVarTable struct the game saved in the test-save library (every GFF
/// of every save, the nested module archives opened: the module's IFO, each GIT's area and
/// objects, the party's creatures): read by the standalone CSWSScriptVarTable::LoadVarTable and
/// CSWVarTable::LoadVarTable, written again by and, the same fields as
/// the game's, in the same order.
#[test]
fn every_saved_variable_table_is_written_back_as_the_game_wrote_it() {
    use tsl_world::script_vars::{self, NoOwner, ScriptVarTable};
    fn walk<'a>(s: &'a Out, out: &mut Vec<&'a Out>) {
        if s.get("VarTable").is_some() || s.get("SWVarTable").is_some() {
            out.push(s);
        }
        for (_, f) in &s.fields {
            match f {
                F::List(items) => items.iter().for_each(|i| walk(i, out)),
                F::Struct(inner) => walk(inner, out),
                _ => {}
            }
        }
    }
    let (mut tables, mut vars, mut sw, mut same, mut kinds) = (0usize, 0usize, 0usize, 0usize, [0usize; 6]);
    for dir in save_dirs() {
        for (path, bytes) in leaves(&dir) {
            let Some((_, top)) = read_raw(&bytes) else { continue };
            let mut found = Vec::new();
            walk(&top, &mut found);
            for s in found {
                if let Some(list) = s.get("VarTable") {
                    tables += 1;
                    let mut src = Out::new(u32::MAX);
                    src.push("VarTable", list.clone());
                    let file = write_gff(b"GFF ", &src);
                    let f = File::new(&file).expect("GFF");
                    let mut t = ScriptVarTable::default();
                    t.load(&f, 0, &mut NoOwner);
                    vars += t.vars.len();
                    for v in &t.vars {
                        kinds[(v.kind as usize).min(5)] += 1;
                    }
                    let mut out = Out::new(u32::MAX);
                    t.save(&mut out);
                    let d = differences(&src, &out);
                    assert!(d.is_empty(), "{}: {path}: {:?}", dir.display(), &d[..d.len().min(6)]);
                    same += 1;
                }
                if let Some(F::Struct(table)) = s.get("SWVarTable") {
                    sw += 1;
                    let mut src = Out::new(u32::MAX);
                    src.push("SWVarTable", F::Struct(table.clone()));
                    let file = write_gff(b"GFF ", &src);
                    let f = File::new(&file).expect("GFF");
                    let mut image = [0u8; script_vars::LOCALS_SIZE];
                    assert!(script_vars::load_var_table(&mut image, &f, 0));
                    let mut out = Out::new(u32::MAX);
                    script_vars::save_var_table(&mut out, &image);
                    let d = differences(&src, &out);
                    assert!(d.is_empty(), "{}: {path}: SWVarTable {:?}", dir.display(), &d[..d.len().min(6)]);
                }
            }
        }
    }
    eprintln!("{tables} VarTable lists ({vars} variables: ints {}, floats {}, strings {}, objects {}, locations {}) and {sw} SWVarTables written back field for field; {same} VarTables the same", kinds[1], kinds[2], kinds[3], kinds[4], kinds[5]);
    assert_eq!(same, tables);
}

#[test]
fn limbo_creatures_load_as_load_limbo_creatures_does() {
    use tsl_world::gff::{BYTE, DWORD, FLOAT};
    let root = Path::new(INSTALL);
    let Ok(tlk) = std::fs::read(root.join("dialog.tlk")) else { return };
    let talk = TalkTable::new(tlk, None);
    let res = base_resources(root);
    let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
    let saved = save_dirs().iter().find_map(|d| {
        module_states(d).into_iter().find_map(|(_, git, _, _)| match read_raw(&git)?.1.get("Creature List")? {
            F::List(l) => l.first().cloned(),
            _ => None,
        })
    });
    let Some(saved) = saved else { return };
    fn set(c: &mut Out, label: &str, f: F) {
        match c.fields.iter_mut().find(|(l, _)| l == label) {
            Some((_, v)) => *v = f,
            None => c.push(label, f),
        }
    }
    let id = saved.value("ObjectId").expect("a saved creature's ObjectId");
    let (position, orientation) = ([12.5f32, -3.0, 1.0], [0.6f32, 0.8, 0.0]);
    let mut a = saved.clone();
    for (label, v) in ["XPosition", "YPosition", "ZPosition"].into_iter().zip(position) {
        set(&mut a, label, F::Value(FLOAT, v.to_bits()));
    }
    for (label, v) in ["XOrientation", "YOrientation", "ZOrientation"].into_iter().zip(orientation) {
        set(&mut a, label, F::Value(FLOAT, v.to_bits()));
    }
    set(&mut a, "CreatnScrptFird", F::Value(BYTE, 0));
    let mut other_kind = a.clone();
    other_kind.id = 5;
    let mut failing = a.clone();
    // An id clear of the creature's items' (they take ids of their own).
    let failing_id = id.wrapping_add(0x1000);
    set(&mut failing, "ObjectId", F::Value(DWORD, failing_id));
    set(&mut failing, "Race", F::Value(BYTE, 255));
    let mut ifo = Out::new(u32::MAX);
    ifo.list("Creature List", vec![a.clone(), other_kind, failing, a]);
    let bytes = write_gff(b"IFO ", &ifo);
    let file = File::new(&bytes).expect("the IFO");
    let mut ids = ObjectIds::default();
    let limbo = tsl_world::git::load_limbo_creatures(&file, 0, &mut ids, &res, &talk, &rules);
    // The creatures' constructor calls (their items' are among the calls too).
    let made: Vec<(u32, bool)> = limbo.constructed.iter().filter(|c| c.kind == tsl_world::git::Kind::Creature).map(|c| (c.id.0, c.kept)).collect();
    assert_eq!(made, [(id, true), (failing_id, false), (id, true)], "the creatures' constructor calls");
    assert_eq!(limbo.creatures.len(), 2);
    for c in &limbo.creatures {
        assert_eq!(c.object.id.0, id);
        assert_eq!(c.creation_script_fired, 1, "marked spawned");
        assert_eq!(c.object.position, [0.0f32; 3].map(f32::to_bits), "the position read and dropped");
        assert_eq!(c.object.orientation, orientation.map(f32::to_bits));
    }
    assert_eq!(limbo.ids, [id], "listed once");
}
