//! The lifecycle's resource functions over tsl-resman's `ResMan`: the standalone engine's
//! resource manager answering as the game's CExoResMan does (an archive that isn't there isn't
//! registered; a folder is, empty; registering a name again rebuilds it and answers 1), its
//! CURRENTGAME: a virtual folder (`ResMan::set_virtual_folder`) holding the file the game would
//! have copied there, and the loader thread's job run in place.

use std::path::{Path, PathBuf};

use tsl_resman::{Kind, ResMan};

use crate::resources::{self, Call, Job, ModuleLoad, Resources};

/// The language folders lists with Steam's language English and no Workshop
/// mods: what the install the tests run against answers.
pub fn default_languages() -> Vec<String> {
    vec!["HD0:localized\\english".to_string()]
}

pub struct SimResources<'a> {
    pub resman: &'a mut ResMan,
    pub languages: Vec<String>,
    /// The module's (CURRENTGAME: holds its saved state).
    pub current_game: u32,
    /// The loader's state and flags after its last job.
    pub job: Job,
    /// The calls made, in order, when set (tests, and the shadow checks' expectations).
    pub log: Option<Vec<Call>>,
}

impl<'a> SimResources<'a> {
    pub fn new(resman: &'a mut ResMan) -> SimResources<'a> {
        SimResources { resman, languages: default_languages(), current_game: 0, job: Job::default(), log: None }
    }

    fn record(&mut self, call: Call) {
        if let Some(log) = self.log.as_mut() {
            log.push(call);
        }
    }
}

impl Resources for SimResources<'_> {
    fn add(&mut self, name: &str, kind: Kind, class: u32) -> bool {
        let registered = self.resman.sources(kind).iter().any(|s| s.name.eq_ignore_ascii_case(name));
        let result = if !registered && kind != Kind::Directory && self.resman.file_for(name, kind).is_none() {
            false
        } else {
            self.resman.add(name, kind, class).is_ok()
        };
        self.record(Call::Add { name: name.to_string(), kind, class, result });
        result
    }

    fn remove(&mut self, name: &str, kind: Kind) -> bool {
        let result = self.resman.remove(name, kind);
        self.record(Call::Remove { name: name.to_string(), kind, result });
        result
    }

    fn exists(&mut self, resref: &str, restype: u16) -> bool {
        // CResRef keeps 16 characters.
        let resref: String = resref.chars().take(16).collect();
        let result = self.resman.lookup(&resref, tsl_formats::ResType(restype), |_| true).is_some();
        self.record(Call::Exists { resref, restype, result });
        result
    }

    fn language_folder(&mut self, index: i32, reversed: bool) -> Option<String> {
        let n = self.languages.len() as i32;
        let i = if reversed { n - 1 - index } else { index };
        (0..n).contains(&i).then(|| self.languages[i as usize].clone())
    }
}

impl ModuleLoad for SimResources<'_> {
    fn load_step(&mut self, _which: u32) -> u32 {
        0
    }

    fn set_load_bar(&mut self, _position: i32) {}

    fn update_screen(&mut self) {}

    fn sleep(&mut self, _ms: u32) {}

    fn start_loader(&mut self, name: &str, mode: u32, current_game: u32) {
        self.job = resources::loader_job(self, name, mode, current_game);
    }

    fn loader_state(&mut self) -> u8 {
        self.job.state
    }

    fn loader_flags(&mut self) -> u8 {
        self.job.flags
    }

    fn set_module_resource_loaded(&mut self, _flags: u8) {}

    fn reset_module_resources_loaded(&mut self) {}

    fn current_game_flag(&mut self) -> u32 {
        self.current_game
    }

    fn set_current_game_flag(&mut self, value: u32) {
        self.current_game = value;
    }
}

/// CServerExoAppInternal::LoadModule's questions over an install's files and a resource
/// manager (`load::Load`): the module's file looked for as the engine does. GAMEINPROGRESS: is
/// `game_in_progress` (a folder holding a save's module states, as the game extracts
/// SAVEGAME.sav there), else empty; the disk always has
/// room (GetFreeDiskSpace answering 0 skips the check). UnloadModule and the load state are the
/// caller's: what LoadModule decided is `target` and the answer.
pub struct InstallLoad<'a> {
    pub resman: &'a mut ResMan,
    pub languages: Vec<String>,
    pub game_in_progress: Option<PathBuf>,
    pub has_module: bool,
    /// The party table's.
    pub count: i32,
    pub estimate: Option<u32>,
    pub status: Option<(u32, u32, u32)>,
    pub target: Option<(String, String, String, u16)>,
    pub kind: Option<u32>,
    /// GAMEINPROGRESS: is a virtual folder now (taken off with its directory).
    virtual_gip: bool,
}

impl<'a> InstallLoad<'a> {
    pub fn new(resman: &'a mut ResMan, game_in_progress: Option<PathBuf>) -> InstallLoad<'a> {
        InstallLoad { resman, languages: default_languages(), game_in_progress, has_module: false, count: 0, estimate: None, status: None, target: None, kind: None, virtual_gip: false }
    }

    fn path(&self, alias: &str) -> PathBuf {
        match &self.game_in_progress {
            Some(dir) if alias.eq_ignore_ascii_case("GAMEINPROGRESS") => dir.clone(),
            _ => self.resman.resolve(&format!("{alias}:")),
        }
    }
}

impl crate::load::Aliases for InstallLoad<'_> {
    fn alias_path(&mut self, alias: &str) -> String {
        let mut p = self.path(alias).to_string_lossy().into_owned();
        if !p.is_empty() && !p.ends_with(['\\', '/']) {
            p.push(std::path::MAIN_SEPARATOR);
        }
        p
    }
}

impl crate::load::Load for InstallLoad<'_> {
    fn has_module(&mut self) -> bool {
        self.has_module
    }
    fn set_loading(&mut self) {}
    fn unload_module(&mut self) {}
    fn create_directory(&mut self, _alias: &str) -> bool {
        true
    }
    fn clean_directory(&mut self, _alias: &str) {}
    fn include_module_in_save(&mut self, name: &str) -> bool {
        let value = self
            .resman
            .read("modulesave", tsl_formats::ResType(2017))
            .ok()
            .flatten()
            .and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok())
            .and_then(|t| {
                let row = t.row_labels.iter().position(|r| r.eq_ignore_ascii_case(name))?;
                t.get(row, "includeinsave").and_then(|v| v.trim().parse::<i32>().ok())
            });
        crate::save::include_module_in_save(value)
    }
    fn game_in_progress(&mut self) -> i32 {
        self.count
    }
    fn set_game_in_progress(&mut self, count: i32) {
        self.count = count;
    }
    fn add_resource_directory(&mut self, alias: &str) {
        if alias.eq_ignore_ascii_case("GAMEINPROGRESS:") {
            // No saved states given: an empty folder (the install's own gameinprogress holds the
            // last session's).
            let files = self.game_in_progress.as_ref().and_then(|dir| std::fs::read_dir(dir).ok()).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect()).unwrap_or_default();
            self.resman.set_virtual_folder("GAMEINPROGRESS", files);
            self.virtual_gip = true;
        }
        SimResources::new(self.resman).add(alias, Kind::Directory, 0);
    }
    fn remove_resource_directory(&mut self, alias: &str) {
        self.resman.remove(alias, Kind::Directory);
        if alias.eq_ignore_ascii_case("GAMEINPROGRESS:") && self.virtual_gip {
            self.resman.clear_virtual_folder("GAMEINPROGRESS");
            self.virtual_gip = false;
        }
    }
    fn exists(&mut self, resref: &str, restype: u16) -> bool {
        SimResources::new(self.resman).exists(resref, restype)
    }
    fn add_modules_folders(&mut self) {
        let mut r = SimResources::new(self.resman);
        r.languages = self.languages.clone();
        resources::add_modules_folders(&mut r);
    }
    fn remove_modules_folders(&mut self) {
        let mut r = SimResources::new(self.resman);
        r.languages = self.languages.clone();
        resources::remove_modules_folders(&mut r);
    }
    fn language_folder(&mut self, index: i32, reversed: bool) -> Option<String> {
        let n = self.languages.len() as i32;
        let i = if reversed { n - 1 - index } else { index };
        (0..n).contains(&i).then(|| self.languages[i as usize].clone())
    }
    fn file_opens(&mut self, name: &str, restype: u16) -> bool {
        let path = crate::load::resolve_file_name(self, name, restype);
        !path.is_empty() && std::fs::File::open(&path).is_ok()
    }
    fn file_size(&mut self, name: &str, restype: u16) -> i32 {
        let path = crate::load::resolve_file_name(self, name, restype);
        std::fs::metadata(&path).map_or(0, |m| m.len() as i32)
    }
    fn directory_list(&mut self, alias: &str) -> Vec<String> {
        if alias.eq_ignore_ascii_case("GAMEINPROGRESS:") && self.game_in_progress.is_none() {
            return Vec::new();
        }
        let dir = self.path(alias.trim_end_matches(':'));
        let mut names: Vec<String> = std::fs::read_dir(dir).map(|d| d.flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        names.sort_by_key(|n| n.to_ascii_lowercase());
        names
    }
    fn set_estimated_save_size(&mut self, value: u32) {
        self.estimate = Some(value);
    }
    fn free_disk_space(&mut self, _alias: &str) -> Option<u64> {
        None
    }
    fn send_save_load_status(&mut self, player: u32, a: u32, b: u32) {
        self.status = Some((player, a, b));
    }
    fn set_load_target(&mut self, name: &str, source: &str, destination: &str, restype: u16) {
        self.target = Some((name.into(), source.into(), destination.into(), restype));
    }
    fn start_load(&mut self, kind: u32) {
        self.kind = Some(kind);
    }
    fn reset_load_bar(&mut self, _name: &str) {}
}

/// The file the game copies into CURRENTGAME: for a module entered from its install files:
/// LoadModule's lift (`load::load_module`) over the install with no saved state (a language
/// folder's modules\<name>.mod, else MODULES:<name>.mod, else the same for .rim).
pub fn module_file(game: &Path, languages: &[String], module: &str) -> Option<PathBuf> {
    load_target(game, languages, module).map(|t| PathBuf::from(t.source))
}

/// What LoadModule hands the copy for a module entered from its install files (`module_file`):
/// the source and CURRENTGAME:'s destination, resolved.
pub fn load_target(game: &Path, languages: &[String], module: &str) -> Option<crate::load::Target> {
    let mut resman = ResMan::new(game);
    let mut h = InstallLoad::new(&mut resman, None);
    h.languages = languages.to_vec();
    let (answer, target) = crate::load::load_module(&mut h, module, 0);
    (answer == 1).then_some(target)
}

/// A module's resources as the game has them once its load has added them: CURRENTGAME:
/// holding `current` (the module's file, or its saved state), then AddModuleResources. The
/// calls made are returned.
pub fn add_module(resman: &mut ResMan, module: &str, current: Option<PathBuf>, saved_state: bool) -> (Job, Vec<Call>) {
    resman.set_virtual_folder("CURRENTGAME", current.into_iter().collect());
    let mut r = SimResources::new(resman);
    r.log = Some(Vec::new());
    r.current_game = saved_state as u32;
    resources::add_module_resources(&mut r, module);
    (r.job, r.log.take().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::{RIM, Replay, loader_job};

    const GAME: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

    fn base(game: &Path) -> ResMan {
        let mut r = ResMan::new(game);
        r.add("HD0:CHITIN", Kind::KeyFile, 0).expect("chitin");
        r.add("RIMS:", Kind::Directory, 0).expect("rims");
        r
    }

    /// Multibyte alias names resolve cleanly without panicking, and FULLPATH: has no leading
    /// separator so Steam Workshop absolute module paths open directly.
    #[test]
    fn any_alias_is_safe() {
        use crate::load::{Aliases, resolve_file_name};
        use crate::resources::MOD;
        let mut r = ResMan::new("no such install");
        let mut h = InstallLoad::new(&mut r, None);
        assert!(h.alias_path("ab\u{20ac}x").ends_with(std::path::MAIN_SEPARATOR));
        assert!(h.alias_path("abc\u{20ac}").ends_with(std::path::MAIN_SEPARATOR));
        assert_eq!(h.alias_path("FULLPATH"), "");
        assert_eq!(resolve_file_name(&mut h, r"FULLPATH:C:\mods\tslrcm\modules\901mal", MOD), r"C:\mods\tslrcm\modules\901mal.mod");
    }

    #[test]
    fn a_mod_module_registers_as_the_game_logged() {
        let game = Path::new(GAME);
        if !game.join("modules").join("001EBO.mod").is_file() {
            return;
        }
        let mut r = base(game);
        let (job, calls) = add_module(&mut r, "001EBO", None, false);
        let names: Vec<String> = calls.iter().filter_map(|c| match c {
            Call::Add { name, result: true, .. } => Some(format!("+{name}")),
            Call::Remove { name, result: true, .. } => Some(format!("-{name}")),
            _ => None,
        }).collect();
        assert_eq!(
            names,
            [
                "+CURRENTGAME:",
                "-CURRENTGAME:",
                "+LIPS:001EBO_loc",
                "+LIPS:localization",
                "+MODULES:",
                "+HD0:localized\\english\\modules",
                "+MODULES:001EBO",
                "-HD0:localized\\english\\modules",
                "-MODULES:",
                "+CURRENTGAME:",
                "-CURRENTGAME:",
            ]
        );
        assert_eq!(job, Job { state: 3, flags: 2 });
        assert!(r.sources(Kind::Encapsulated).iter().any(|s| s.name == "MODULES:001EBO"));
    }

    /// A module with no .mod (401DXN): its _s.rim from MODULES:, its _dlg.erf, and the main
    /// rim from CURRENTGAME:, where LoadModule copied it.
    #[test]
    fn a_rim_module_takes_its_rim_from_currentgame() {
        let game = Path::new(GAME);
        if !game.join("modules").join("401DXN.rim").is_file() {
            return;
        }
        let languages = default_languages();
        let file = module_file(game, &languages, "401dxn").expect("401dxn's file");
        assert!(file.to_string_lossy().to_ascii_lowercase().ends_with("401dxn.rim"));
        let mut r = base(game);
        let (job, _) = add_module(&mut r, "401dxn", Some(file), false);
        assert_eq!(job, Job { state: 2, flags: 8 | 1 });
        let images: Vec<&str> = r.sources(Kind::Image).iter().map(|s| s.name.as_str()).collect();
        assert!(images.contains(&"MODULES:401dxn_s") && images.contains(&"CURRENTGAME:401dxn"), "{images:?}");
        assert!(r.read("module", tsl_formats::ResType(2014)).unwrap().is_some(), "module.ifo from the copied rim");
    }

    /// Every module of the install: added and removed again, the manager back where it began,
    /// and the replay of the calls made answering the same calls with no differences.
    #[test]
    fn every_module_adds_and_removes_cleanly() {
        let game = Path::new(GAME);
        let Ok(entries) = std::fs::read_dir(game.join("modules")) else { return };
        let mut modules: Vec<String> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                let (stem, ext) = name.rsplit_once('.')?;
                ((ext == "mod" || ext == "rim") && !stem.ends_with("_s") && !stem.ends_with("_dlg") && !stem.ends_with("_loc")).then(|| stem.to_string())
            })
            .collect();
        modules.sort();
        modules.dedup();
        let languages = default_languages();
        let mut checked = 0;
        let mut failed = Vec::new();
        for module in &modules {
            let mut r = base(game);
            let before: Vec<String> = [Kind::Directory, Kind::Encapsulated, Kind::Image].iter().flat_map(|&k| r.sources(k).iter().map(|s| s.name.clone()).collect::<Vec<_>>()).collect();
            let file = module_file(game, &languages, module);
            let (job, calls) = add_module(&mut r, module, file, false);
            // A .mod holding a rim of the module's own name (TSLRCM's 235tel.mod) makes the game
            // try CURRENTGAME:'s copy as a rim, which isn't there: the job ends failed (4), as
            // the game's does; nothing reads that state but the wait.
            if job.state == 4 {
                failed.push(module.clone());
            }
            assert!(r.read("module", tsl_formats::ResType(2014)).unwrap().is_some(), "{module}: no module.ifo");
            // The replay over the calls made answers them all, in order.
            let mut replay = Replay::new(&calls, languages.clone());
            let replayed = loader_job_and_add(&mut replay, module, job);
            assert!(replayed.is_empty(), "{module}: {replayed:?}");
            let mut s = SimResources::new(&mut r);
            resources::remove_module_resources(&mut s, &format!("CURRENTGAME:{module}"));
            let after: Vec<String> = [Kind::Directory, Kind::Encapsulated, Kind::Image].iter().flat_map(|&k| r.sources(k).iter().map(|s| s.name.clone()).collect::<Vec<_>>()).collect();
            assert_eq!(before, after, "{module}");
            checked += 1;
        }
        eprintln!("{checked} modules added and removed; the job failed (4) for {failed:?}");
        assert!(checked > 80 || modules.is_empty());
        // The replay notices a different call.
        let calls = [Call::Exists { resref: "x".into(), restype: RIM, result: false }];
        let mut replay = Replay::new(&calls, Vec::new());
        let _ = loader_job(&mut replay, "y", 0, 0);
        assert!(!replay.finish().is_empty());
    }

    /// AddModuleResources over a replay of everything (the job's calls inline, as the
    /// standalone host makes them).
    fn loader_job_and_add(replay: &mut Replay, module: &str, job: Job) -> Vec<String> {
        struct Inline<'r, 'a>(&'r mut Replay<'a>, Job);
        impl Resources for Inline<'_, '_> {
            fn add(&mut self, name: &str, kind: Kind, class: u32) -> bool {
                self.0.add(name, kind, class)
            }
            fn remove(&mut self, name: &str, kind: Kind) -> bool {
                self.0.remove(name, kind)
            }
            fn exists(&mut self, resref: &str, restype: u16) -> bool {
                self.0.exists(resref, restype)
            }
            fn language_folder(&mut self, index: i32, reversed: bool) -> Option<String> {
                self.0.language_folder(index, reversed)
            }
        }
        impl ModuleLoad for Inline<'_, '_> {
            fn load_step(&mut self, _: u32) -> u32 {
                0
            }
            fn set_load_bar(&mut self, _: i32) {}
            fn update_screen(&mut self) {}
            fn sleep(&mut self, _: u32) {}
            fn start_loader(&mut self, name: &str, mode: u32, current_game: u32) {
                let got = loader_job(self, name, mode, current_game);
                assert_eq!(got, self.1);
            }
            fn loader_state(&mut self) -> u8 {
                self.1.state
            }
            fn loader_flags(&mut self) -> u8 {
                self.1.flags
            }
            fn set_module_resource_loaded(&mut self, _: u8) {}
            fn reset_module_resources_loaded(&mut self) {}
            fn current_game_flag(&mut self) -> u32 {
                0
            }
            fn set_current_game_flag(&mut self, _: u32) {}
        }
        let calls = replay.calls;
        let mut inline = Inline(replay, job);
        resources::add_module_resources(&mut inline, module);
        let at = inline.0.at;
        let mut d = std::mem::take(&mut inline.0.differences);
        if at < calls.len() {
            d.push(format!("{} calls left", calls.len() - at));
        }
        d
    }
}
