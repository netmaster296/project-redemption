//! A save off the game, from a save folder: the game's files it needs (`GameEnv`: the
//! install's base resources, chitin.key and override/, the rules' 2DAs, the talk table
//! globalcat.2da and modulesave.2da), a save folder loaded into tsl-world through them, and
//! the folder written again as CServerExoAppInternal::SaveGame writes one (`game`).
//! tsl-cli's `save write` and redemption F5 both go through here.

use std::path::Path;

use tsl_formats::ResType;
use tsl_formats::twoda::TwoDA;
use tsl_resman::{Kind, ResMan};

use crate::git::Resources;
use crate::loc::Talk;
use crate::rules::TableSet;
use crate::talk::TalkTable;

use super::game::{GAME_FILE, INFO_FILE, Nfo, SavedGame};

/// The game's files a save needs.
pub struct GameEnv {
    pub res: ResMan,
    pub rules: TableSet,
    pub talk: TalkTable,
    /// globalcat.2da, which the global variable table is built from before a save's values
    /// are read into it.
    pub globalcat: Option<Vec<u8>>,
    /// modulesave.2da: a module whose row says includeinsave 0 isn't saved.
    modulesave: Option<TwoDA>,
}

/// How a save is written.
#[derive(Clone, Debug, Default)]
pub struct WriteOptions {
    /// Keep the loaded save's timestamp and archive dates (to compare the write with it).
    pub keep_times: bool,
    /// Write every module state through tsl-world (the game copies the ones it isn't in).
    pub all_modules: bool,
    /// The save's name on the load screen (SAVEGAMENAME); none keeps the loaded save's.
    pub name: Option<Vec<u8>>,
    /// The save's number (SAVENUMBER); none keeps the loaded save's.
    pub number: Option<u32>,
    /// Write over a save already in the folder (a quicksave); else refuse to.
    pub overwrite: bool,
    /// savenfo.res as a manual save writes it (`SavedGame::set_nfo`; its name, number and
    /// time are `name`, `number` and the clock unless it sets them): AREANAME, the play time,
    /// the cheat flag and the portraits.
    pub nfo: Option<Nfo>,
    /// Screen.tga, the screenshot taken when the save was asked for.
    pub screen: Option<Vec<u8>>,
}

/// What a write did.
#[derive(Clone, Debug)]
pub struct Written {
    /// Each file and its size.
    pub files: Vec<(String, usize)>,
    /// The module whose state tsl-world wrote (none: the save holds no state for its module).
    pub module: Option<String>,
    /// Party members whose files were written.
    pub members: usize,
    /// SAVEGAME.sav's entries.
    pub entries: usize,
}

impl GameEnv {
    /// The install at `root`.
    pub fn open(root: &Path) -> Result<GameEnv, String> {
        let mut res = ResMan::new(root);
        res.add("HD0:CHITIN", Kind::KeyFile, 0).map_err(|e| format!("chitin.key: {e}"))?;
        res.add("OVERRIDE:", Kind::Directory, 0).map_err(|e| format!("override: {e}"))?;
        let twoda = ResType::from_extension("2da").ok_or("no 2da type")?;
        let rules = TableSet::load(1, |n| res.read(n, twoda).ok().flatten());
        let tlk = std::fs::read(root.join("dialog.tlk")).map_err(|e| format!("dialog.tlk: {e}"))?;
        let talk = TalkTable::new(tlk, std::fs::read(root.join("dialogf.tlk")).ok());
        let globalcat = res.read("globalcat", twoda).map_err(|e| format!("globalcat.2da: {e}"))?;
        let modulesave = res.read("modulesave", twoda).ok().flatten().and_then(|b| TwoDA::parse(&b).ok());
        Ok(GameEnv { res, rules, talk, globalcat, modulesave })
    }

    /// IncludeModuleInSave: modulesave.2da's includeinsave on the module's row. A module
    /// without a row (or without the table) is saved.
    pub fn include(&self, module: &str) -> bool {
        let Some(t) = &self.modulesave else { return true };
        let row = t.row_labels.iter().position(|r| r.eq_ignore_ascii_case(module));
        row.and_then(|r| t.get(r, "includeinsave")).and_then(|v| v.trim().parse::<i32>().ok()).is_none_or(|v| v != 0)
    }

    /// The save folder `dir` into tsl-world.
    pub fn load(&self, dir: &Path) -> Result<SavedGame, String> {
        SavedGame::load(dir, self.globalcat.as_deref(), &self.res, &self.talk, &self.rules)
    }

    /// The base of a game never saved (`SavedGame::new_game`): the global table from this install's
    /// globalcat.2da, the party table clears with one cost multiplier per row of its
    /// baseitems.2da.
    pub fn new_game(&self) -> SavedGame {
        let base_items = ResType::from_extension("2da").and_then(|t| self.res.read("baseitems", t).ok().flatten()).and_then(|b| TwoDA::parse(&b).ok()).map_or(0, |t| t.row_labels.len());
        SavedGame::new_game(self.globalcat.as_deref(), super::party::PartyTable::cleared(base_items).save(), build_now())
    }

    /// The save's files as the game writes them, its archives dated `build`.
    pub fn files(&self, saved: &SavedGame, build: (u32, u32), all_modules: bool) -> Vec<(String, Vec<u8>)> {
        let include = |m: &str| self.include(m);
        let every = all_modules.then_some((&self.res as &dyn Resources, &self.talk as &dyn Talk));
        saved.files(&self.rules, build, &include, every)
    }

    /// The save written into the folder `out` (made if need be), its info set as `options`
    /// says: the name and number given, and the time now unless the times are kept. The files
    /// are written by the save's steps (tsl-module's `save_steps`, through
    /// `orchestration`): PARTYTABLE.res, GLOBALVARS.res, savenfo.res and SAVEGAME.sav in that
    /// order, Screen.tga first and the folder's other files last.
    pub fn write(&self, saved: &mut SavedGame, out: &Path, options: &WriteOptions) -> Result<Written, String> {
        if let Some(why) = forbidden(out) {
            return Err(format!("{}: won't write into {why}", out.display()));
        }
        if !options.overwrite && (out.join(INFO_FILE).exists() || out.join(GAME_FILE).exists()) {
            return Err(format!("{}: already holds a save", out.display()));
        }
        let build = self.prepare(saved, options);
        let done = self.save_steps_into(saved, out, build, options)?;
        Ok(Written {
            files: done.files,
            module: saved.module.as_ref().map(|m| m.name.clone()),
            members: saved.members.len(),
            entries: saved.in_progress.len(),
        })
    }

    /// Minimal offline GameEnv for unit tests (empty ResMan, TableSet, TalkTable).
    #[cfg(test)]
    pub(super) fn open_empty() -> GameEnv {
        GameEnv {
            res: ResMan::new(Path::new(".")),
            rules: TableSet::new(1),
            talk: TalkTable::new(Vec::new(), None),
            globalcat: None,
            modulesave: None,
        }
    }

    /// The save's info set as `options` says (the name and number given, the time now unless the
    /// times are kept, a manual save's savenfo.res, the screenshot): the archives' date.
    pub(super) fn prepare(&self, saved: &mut SavedGame, options: &WriteOptions) -> (u32, u32) {
        let (build, timestamp) = if options.keep_times { (saved.build, None) } else { (build_now(), Some(filetime_local_now())) };
        let existing_timestamp = match saved.info.get("TIMESTAMP") {
            Some(super::gff::F::Data(_, d)) if d.len() == 8 => Some(u64::from_le_bytes(d[..8].try_into().unwrap_or([0; 8]))),
            _ => None,
        };
        saved.set_info(options.name.as_deref(), options.number, timestamp);
        if let Some(nfo) = &options.nfo {
            let mut nfo = nfo.clone();
            if options.name.is_some() {
                nfo.name = options.name.clone().unwrap_or_default();
            }
            if let Some(n) = options.number {
                nfo.number = n;
            }
            nfo.timestamp = if options.keep_times {
                existing_timestamp.unwrap_or(nfo.timestamp)
            } else {
                timestamp.unwrap_or(nfo.timestamp)
            };
            saved.set_nfo(&nfo);
        }
        if let Some(s) = &options.screen {
            saved.screen = Some(s.clone());
        }
        build
    }
}

/// Folders a write must never target directly (such as a storefront's cloud-sync folder).
pub fn forbidden(out: &Path) -> Option<&'static str> {
    let text = out.to_string_lossy().to_ascii_lowercase().replace('\\', "/");
    if text.split('/').any(|part| part == "cloudsaves") {
        return Some("the game's cloudsaves folder");
    }
    None
}

/// Now as a Windows FILETIME (100 ns ticks since 1601), savenfo.res's TIMESTAMP.
pub fn filetime_now() -> u64 {
    // Clock rule (render/src/frame_clock.rs): a save's stamp is the game's own wall clock; nothing but the bytes of the stamp follows it.
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (since.as_secs() + 11_644_473_600) * 10_000_000 + since.subsec_nanos() as u64 / 100
}

/// : the local clock (GetLocalTime) read as a FILETIME, which is what savenfo.res's
/// TIMESTAMP holds. Elsewhere than Windows the UTC time. tsl-app's standalone table registers it
/// . The one difference: when
/// SystemTimeToFileTime fails, the engine does not test it and returns its FILETIME local's stack
/// leftovers; this falls back to `filetime_now`.
pub fn filetime_local_now() -> u64 {
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default)]
        struct SystemTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        unsafe extern "system" {
            fn GetLocalTime(time: *mut SystemTime);
            fn SystemTimeToFileTime(time: *const SystemTime, file: *mut [u32; 2]) -> i32;
        }
        let mut t = SystemTime::default();
        let mut f = [0u32; 2];
        // SAFETY: both calls fill the structs they are given.
        let ok = unsafe {
            GetLocalTime(&mut t);
            SystemTimeToFileTime(&t, &mut f)
        };
        if ok != 0 {
            return (u64::from(f[1]) << 32) | u64::from(f[0]);
        }
    }
    filetime_now()
}

/// Today as CERFFile::WriteHeader dates an archive (the year since 1900 and the day of the
/// year; the game takes the local time, this UTC).
pub fn build_now() -> (u32, u32) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    super::erf::date_of(now, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forbidden_folders() {
        assert_eq!(forbidden(Path::new(r"D:\game\cloudsaves\000001 - Game1")), Some("the game's cloudsaves folder"));
        assert_eq!(forbidden(Path::new("D:/game/saves/000011 - Game11")), None);
        assert_eq!(forbidden(Path::new("C:/scratch/rt001")), None);
    }

    #[test]
    fn filetime_is_after_2026() {
        // 2026-01-01 as a FILETIME.
        assert!(filetime_now() > 134_000_000_000_000_000);
    }

    #[test]
    fn keep_times_preserves_existing_timestamp_with_nfo() {
        let env = GameEnv::open_empty();
        let mut saved = SavedGame::new_game(None, super::super::gff::Out::new(u32::MAX), (126, 42));
        let orig_ts = 133_999_888_777_666_555u64;
        saved.info.dword64("TIMESTAMP", orig_ts);
        let opts = WriteOptions {
            keep_times: true,
            nfo: Some(Nfo { name: b"Manual".to_vec(), ..Nfo::default() }),
            ..WriteOptions::default()
        };
        let build = env.prepare(&mut saved, &opts);
        assert_eq!(build, (126, 42));
        assert_eq!(saved.info.get("TIMESTAMP"), Some(&super::super::gff::F::Data(crate::gff::DWORD64, orig_ts.to_le_bytes().to_vec())));
    }
}
