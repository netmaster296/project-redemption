//! The party follow info against the saves the game wrote: every FollowInfo struct of the test-save
//! library (<test-saves> read only) - a module's player (module.ifo's Mod_PlayerList), the
//! party's files (availnpcN.utc, pc.utc) - read by CSWSCreaturePartyFollowInfo::Load over a fresh
//! follow info and written again by its saver gives the stored struct back, field
//! for field, in order and type; each is the constructor's (SaveCreature's SetInParty(0, 1) and
//! (member, 1) around it make a new one), and LoadFollowInfo makes it for a creature without one.
//! And no saved GIT creature (what LoadCreature, LoadFollowInfo's only caller, reads) has one.
//!
//! Without the saves the test passes without checking anything.

use std::path::Path;

use tsl_formats::ResType;
use tsl_formats::archive::Archive;
use tsl_formats::erf::Erf;
use tsl_world::creature_follow::FollowInfo;
use tsl_world::gff::{File, Reader};
use tsl_world::save::Out;
use tsl_world::save::gff::Raw;
use tsl_world::{Creature, ObjectId};

const SAVES: &str = match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" };

#[derive(Default)]
struct Tally {
    structs: usize,
    fresh: usize,
    git_creatures: usize,
    git_follow_infos: usize,
    differences: Vec<String>,
}

impl Tally {
    /// The FollowInfo struct under `parent`, if any: loaded, saved, compared.
    fn check(&mut self, what: &str, bytes: &[u8], parent: u32) {
        let file = File::new(bytes).expect("a GFF");
        let Some(s) = file.struct_from_struct(parent, b"FollowInfo") else { return };
        self.structs += 1;
        let mut f = FollowInfo::new();
        f.load(&file, s);
        let mut written = Out::new(0);
        f.save(&mut written);
        let stored = Raw::new(bytes).and_then(|r| r.read(s)).expect("the stored struct");
        if written != stored {
            self.differences.push(format!("{what}: stored {stored:?}, written {written:?}"));
        }
        if f == FollowInfo::new() {
            self.fresh += 1;
        }
        let mut c = Creature::new(ObjectId(1));
        c.load_follow_info(&file, parent);
        if c.follow_info != Some(f) {
            self.differences.push(format!("{what}: LoadFollowInfo gave {:?}", c.follow_info));
        }
    }
}

#[test]
fn every_saved_follow_info_loads_and_saves_as_the_game_wrote_it() {
    if !Path::new(SAVES).is_dir() {
        return;
    }
    let [utc, sav, ifo, git] = ["utc", "sav", "ifo", "git"].map(|x| ResType::from_extension(x).unwrap());
    let mut dirs: Vec<_> = std::fs::read_dir(SAVES).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    let mut t = Tally::default();
    for dir in dirs {
        let Ok(archive) = Archive::open(dir.join("SAVEGAME.sav")) else { continue };
        let save = dir.file_name().unwrap().to_string_lossy().to_string();
        for entry in archive.entries.iter().filter(|e| e.restype == utc) {
            let Ok(bytes) = archive.read(entry) else { continue };
            t.check(&format!("{save} {}", entry.file_name()), &bytes, 0);
        }
        for entry in archive.entries.iter().filter(|e| e.restype == sav) {
            let Ok(bytes) = archive.read(entry) else { continue };
            let Ok(module) = Erf::parse(bytes) else { continue };
            for e in module.entries.iter().filter(|e| e.restype == ifo || e.restype == git) {
                let Ok(data) = module.read(e) else { continue };
                let Some(file) = File::new(data) else { continue };
                let top = file.top_level().unwrap_or(0);
                let label: &[u8] = if e.restype == ifo { b"Mod_PlayerList" } else { b"Creature List" };
                let Some(list) = file.list(top, label) else { continue };
                for i in 0..file.list_count(&list) {
                    let Some(s) = file.list_element(&list, i) else { continue };
                    if e.restype == ifo {
                        t.check(&format!("{save} {} player {i}", entry.file_name()), data, s);
                    } else {
                        t.git_creatures += 1;
                        t.git_follow_infos += file.struct_from_struct(s, b"FollowInfo").is_some() as usize;
                    }
                }
            }
        }
    }
    eprintln!(
        "{} FollowInfo structs ({} fresh: the constructor's), {} saved GIT creatures ({} with one); {} differences",
        t.structs,
        t.fresh,
        t.git_creatures,
        t.git_follow_infos,
        t.differences.len()
    );
    for d in t.differences.iter().take(20) {
        eprintln!("  {d}");
    }
    assert!(t.structs > 500, "the saves' follow infos: {}", t.structs);
    assert!(t.differences.is_empty(), "{} follow infos not as the game wrote them", t.differences.len());
    assert_eq!(t.fresh, t.structs, "SaveCreature writes a fresh follow info");
    assert_eq!(t.git_follow_infos, 0);
}
