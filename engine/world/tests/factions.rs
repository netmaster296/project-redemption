//! CFactionManager's load and save (tsl-world factions.rs) over the install's repute.2da and
//! every saved REPUTE.fac in <test-saves>
//!
//! - A save: CSWSModule::LoadModuleStart's order (LoadFactionsFromSaveGame over FactionList, then
//! SaveReputations over RepList, which runs LoadReputations first), then savers
//! (SaveFactions, LoadReputationsFromSaveGame): the lists must be the stored ones field for
//! field (struct ids, labels, types, values, order). A reputation the game set to exactly 100
//! where repute.2da has another value can't round-trip (the saver leaves 100s out): the test
//! counts any such pair as an explained difference rather than hiding it.
//! - No save: LoadFactions then LoadReputations over repute.2da: one faction per row, the named
//! slots, and every matrix cell against the 2DA's own cell.

use std::path::Path;

use tsl_formats::ResType;
use tsl_formats::archive::Archive;
use tsl_resman::{Kind, ResMan};
use tsl_world::c2da::C2da;
use tsl_world::factions::{Manager, SLOTS};
use tsl_world::gff::{File, Reader};
use tsl_world::save::gff::{F, Out, read_raw};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

fn repute() -> Option<C2da> {
    let root = Path::new(INSTALL);
    if !root.join("chitin.key").is_file() {
        return None;
    }
    let mut res = ResMan::new(root);
    res.add("HD0:CHITIN", Kind::KeyFile, 0).expect("chitin.key");
    res.add("OVERRIDE:", Kind::Directory, 0).expect("override");
    let bytes = res.read("repute", ResType::from_extension("2da").expect("2da")).ok().flatten()?;
    C2da::load(&bytes).ok()
}

fn saved_factions() -> Vec<(String, Vec<u8>)> {
    let Ok(folders) = std::fs::read_dir(match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }) else { return Vec::new() };
    let fac = ResType::from_extension("fac").expect("fac");
    let mut folders: Vec<_> = folders.flatten().map(|f| f.path()).collect();
    folders.sort();
    let mut out = Vec::new();
    for folder in folders {
        let Ok(archive) = Archive::open(folder.join("SAVEGAME.sav")) else { continue };
        for e in archive.entries.iter().filter(|e| e.restype == fac) {
            if let Ok(bytes) = archive.read(e) {
                out.push((folder.file_name().unwrap_or_default().to_string_lossy().into_owned(), bytes.to_vec()));
            }
        }
    }
    out
}

#[test]
fn the_default_load_is_repute_2da() {
    let Some(t) = repute() else { return };
    let mut m = Manager::new();
    assert_eq!(m.load_factions(false, &t), 1);
    m.load_reputations(&t);
    let rows = t.rows();
    assert_eq!(m.factions.as_ref().unwrap().len() as i32, rows);
    assert_eq!(m.count, rows - 1);
    for (i, f) in m.factions.as_ref().unwrap().iter().enumerate() {
        let f = f.as_ref().unwrap();
        assert_eq!((f.index, f.parent, f.global), (i as i32, 0xffff_ffff, 1));
        assert_eq!(f.name, t.string_entry(i as i32, b"LABEL").0);
        if let Some(slot) = SLOTS.iter().position(|s| s.as_bytes().eq_ignore_ascii_case(&f.name)) {
            assert_eq!(m.slots[slot], Some(i));
        }
    }
    // Every cell (row, column) the setter accepts holds the 2DA's value, clamped.
    let mut checked = 0;
    for row in 0..rows {
        for column in 1..t.columns() {
            if column > m.count || row > m.count {
                continue;
            }
            let (v, found) = t.int_entry_at(row, column);
            assert!(found, "repute.2da ({row}, {column}) is there");
            let index = (row * m.count + column - 1) as usize;
            assert_eq!(m.reputations.as_ref().unwrap()[index], v.unwrap().clamp(0, 100), "({row}, {column})");
            checked += 1;
        }
    }
    eprintln!("repute.2da: {rows} factions, {} columns, {checked} cells", t.columns());
    assert!(checked > 0);
}

#[test]
fn every_saved_repute_fac_is_written_back() {
    let Some(t) = repute() else { return };
    let files = saved_factions();
    if files.is_empty() {
        eprintln!("no test saves: nothing checked");
        return;
    }
    let (mut same, mut explained) = (0, 0);
    let mut differ = Vec::new();
    let mut planted = None;
    for (name, data) in &files {
        let f = File::new(data).expect("a GFF");
        let top = f.top_level().expect("top");
        let (_, stored) = read_raw(data).expect("raw");
        let mut m = Manager::new();
        let Some(list) = f.list(top, b"FactionList") else {
            differ.push(format!("{name}: no FactionList"));
            continue;
        };
        assert_eq!(m.load_factions_from_save(&f, &list, &t), 1);
        if let Some(reps) = f.list(top, b"RepList") {
            m.load_reputation_list(&f, &reps, &t);
        }
        let factions = m.save_factions().expect("every faction there");
        let reps = m.save_reputation_list().expect("a matrix");
        let want_factions = match stored.get("FactionList") {
            Some(F::List(l)) => l.clone(),
            _ => Vec::new(),
        };
        let want_reps = match stored.get("RepList") {
            Some(F::List(l)) => l.clone(),
            _ => Vec::new(),
        };
        if factions != want_factions {
            differ.push(format!("{name}: FactionList: lift {} elements, stored {}; first difference {:?}", factions.len(), want_factions.len(), first_diff(&factions, &want_factions)));
            continue;
        }
        if reps == want_reps {
            same += 1;
        } else if hundreds_explain(&reps, &want_reps, &m, &t) {
            explained += 1;
        } else {
            differ.push(format!("{name}: RepList: lift {} elements, stored {}; first difference {:?}", reps.len(), want_reps.len(), first_diff(&reps, &want_reps)));
        }
        if planted.is_none() && reps.len() > 1 {
            let mut swapped = reps.clone();
            swapped.swap(0, 1);
            planted = Some(swapped != want_reps);
        }
    }
    eprintln!("{} saved REPUTE.fac: {same} written back the same, {explained} differ only by reputations set to 100 the saver leaves out", files.len());
    assert!(differ.is_empty(), "{}", differ.join("\n"));
    assert!(same > 0);
    assert_eq!(planted, Some(true));
}

fn first_diff(a: &[Out], b: &[Out]) -> Option<(usize, Option<Out>, Option<Out>)> {
    let n = a.len().max(b.len());
    (0..n).find(|&i| a.get(i) != b.get(i)).map(|i| (i, a.get(i).cloned(), b.get(i).cloned()))
}

/// The lift's list has extra (b, a, repute.2da's value) entries the stored one lacks and nothing
/// else differs (ignoring the running struct ids): reputations the game had set to 100.
fn hundreds_explain(mine: &[Out], stored: &[Out], m: &Manager, t: &C2da) -> bool {
    let key = |o: &Out| (o.value("FactionID1"), o.value("FactionID2"), o.value("FactionRep"));
    let stored_keys: Vec<_> = stored.iter().map(key).collect();
    let mut rest = stored_keys.clone();
    for o in mine {
        let k = key(o);
        if let Some(i) = rest.iter().position(|s| *s == k) {
            rest.remove(i);
            continue;
        }
        // Extra in the lift: must be the 2DA's own value for a pair the save doesn't list.
        let (Some(b), Some(a), Some(v)) = k else { return false };
        let _ = m;
        let from_2da = t.int_entry_at(b as i32, a as i32).0.unwrap_or(-1);
        if from_2da.clamp(0, 100) as u32 != v {
            return false;
        }
    }
    rest.is_empty()
}
