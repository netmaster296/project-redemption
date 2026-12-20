//! The journal over the install's global.jrl and plot.2da, and the test saves' journals loaded
//! through SetState, the day and the time and saved again.

use std::path::Path;

use tsl_formats::ResType;
use tsl_formats::gff::{Gff, Value};
use tsl_journal::{Entry, Exo, Journal, NoPlayer, Saved};
use tsl_resman::{Kind, ResMan};
use tsl_world::c2da::C2da;
use tsl_world::gff::{File, Reader};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };
const SAVES: &str = match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" };

fn resman() -> Option<ResMan> {
    let root = Path::new(INSTALL);
    if !root.join("chitin.key").is_file() {
        return None;
    }
    let mut res = ResMan::new(root);
    res.add("HD0:CHITIN", Kind::KeyFile, 0).expect("chitin.key");
    res.add("OVERRIDE:", Kind::Directory, 0).expect("override");
    Some(res)
}

/// global.jrl's and plot.2da's bytes, by the game's precedence.
fn data() -> Option<(Vec<u8>, Vec<u8>)> {
    let res = resman()?;
    let jrl = res.read("global", ResType(0x808)).ok().flatten().expect("global.jrl");
    let plot = res.read("plot", ResType::from_extension("2da").expect("2da")).ok().flatten().expect("plot.2da");
    Some((jrl, plot))
}

fn strref(v: Option<&Value>) -> u32 {
    match v {
        Some(Value::LocString(l)) => l.strref.unwrap_or(u32::MAX),
        other => panic!("not a CExoLocString: {other:?}"),
    }
}

#[test]
fn every_state_of_global_jrl_fills_the_entry_as_the_file_says() {
    let Some((jrl, plot)) = data() else { return };
    let r = File::new(&jrl).expect("JRL");
    let table = C2da::load(&plot).expect("plot.2da");
    let gff = Gff::parse(&jrl).expect("global.jrl");
    let Some(Value::List(categories)) = gff.root.get("Categories") else { panic!("no Categories") };
    let (mut states, mut with_xp) = (0, 0);
    for cat in categories {
        let Some(Value::String(tag)) = cat.get("Tag") else { panic!("Tag") };
        if tag.is_empty() {
            continue;
        }
        // The first category with this tag answers (case-insensitive).
        let first = categories.iter().find(|c| matches!(c.get("Tag"), Some(Value::String(t)) if t.eq_ignore_ascii_case(tag))).unwrap();
        if !std::ptr::eq(first, cat) {
            continue;
        }
        let (Some(Value::Dword(priority)), Some(Value::Int(index)), Some(Value::Int(planet))) = (cat.get("Priority"), cat.get("PlotIndex"), cat.get("PlanetID")) else {
            panic!("{tag}: Priority DWORD, PlotIndex and PlanetID INT expected: {:?}", cat.fields);
        };
        let Some(Value::List(entries)) = cat.get("EntryList") else { panic!("EntryList") };
        for (k, e) in entries.iter().enumerate() {
            let (Some(Value::Dword(id)), Some(Value::Word(end))) = (e.get("ID"), e.get("End")) else { panic!("{tag} {k}: ID DWORD, End WORD") };
            if entries[..k].iter().any(|o| o.get("ID") == e.get("ID")) {
                continue;
            }
            let mut j = Journal::default();
            let mut h = NoPlayer { plot: Some(&table) };
            let p: Exo = Some(tag.as_bytes().to_vec());
            tsl_journal::set_state(&mut j, &mut h, Some(&r as &dyn Reader), &p, *id as i32, false).unwrap();
            let got: &Entry = &j.entries[0];
            assert_eq!(got.plot.as_deref(), Some(tag.to_ascii_lowercase().as_bytes()));
            assert_eq!((got.name.strref, got.priority, got.plot_index, got.planet, got.picture), (strref(cat.get("Name")), *priority, *index, *planet, 0), "{tag}");
            assert_eq!((got.state, got.text.strref, got.end()), (*id as i32, strref(e.get("Text")), *end & 1 != 0), "{tag} {id}");
            let xp = match e.get("XP_Percentage") {
                Some(Value::Float(p)) => {
                    let base = table.int_entry(*index, b"XP").0.unwrap_or(0);
                    with_xp += usize::from(base != 0 && *p != 0.0);
                    tsl_rules::ftol(base as f64 * *p as f64 + 0.5)
                }
                None => 0,
                other => panic!("{tag} {id}: XP_Percentage {other:?}"),
            };
            assert_eq!(got.xp, xp, "{tag} {id}");
            states += 1;
        }
    }
    eprintln!("{} categories, {states} states, {with_xp} giving experience", categories.len());
    assert!(states > 500 && with_xp > 100);
}

#[test]
fn quest_experience_reads_a_field_tsl_lacks() {
    let Some((jrl, _)) = data() else { return };
    let r = File::new(&jrl).expect("JRL");
    // GetJournalQuestExperience reads the category's "XP" DWORD: no category has one.
    assert_eq!(tsl_journal::quest_experience(Some(&r as &dyn Reader), b"tutorial_garage"), 0);
    assert_eq!(tsl_journal::quest_experience(None, b"tutorial_garage"), 0);
}

#[test]
fn the_test_saves_journals_load_and_save_byte_for_byte() {
    use tsl_world::save::party::{JournalEntry, PartyTable, write_party_table};
    let Some((jrl, plot)) = data() else { return };
    let r = File::new(&jrl).expect("JRL");
    let table = C2da::load(&plot).expect("plot.2da");
    let Ok(dirs) = std::fs::read_dir(SAVES) else { return };
    let mut dirs: Vec<_> = dirs.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    let (mut saves, mut same, mut entries, mut xp) = (0, 0, 0, 0);
    for dir in dirs {
        let Ok(bytes) = std::fs::read(dir.join("PARTYTABLE.res")) else { continue };
        let pt = File::new(&bytes).expect("PT");
        let costs = pt.list(0, b"PT_COST_MULT_LIST").map_or(0, |l| pt.list_count(&l)) as usize;
        let mut t = PartyTable::default();
        t.load(&pt, 0, costs);
        let saved: Vec<Saved> = t.journal.iter().map(|e| Saved { plot: e.plot.clone(), state: e.state, date: e.date, time: e.time }).collect();
        let mut j = Journal::default();
        let mut h = NoPlayer { plot: Some(&table) };
        tsl_journal::load_party_journal(&mut j, &mut h, Some(&r as &dyn Reader), &saved).unwrap();
        // Loading leaves the CHANGED flag clear on every entry global.jrl knows.
        assert!(j.entries.iter().all(|e| e.flags & tsl_journal::flag::CHANGED == 0), "{}", dir.display());
        entries += j.entries.len();
        xp += j.entries.iter().filter(|e| e.xp != 0).count();
        t.journal = tsl_journal::saved(&j).into_iter().map(|s| JournalEntry { plot: s.plot, state: s.state, date: s.date, time: s.time }).collect();
        saves += 1;
        let out = write_party_table(&t.save());
        if out == bytes {
            same += 1;
        } else {
            eprintln!("{}: {} bytes vs {}", dir.display(), bytes.len(), out.len());
        }
    }
    eprintln!("{saves} PARTYTABLE.res: {same} byte for byte through the journal ({entries} entries, {xp} with experience)");
    assert_eq!(same, saves);
    assert!(entries > 0);
}
