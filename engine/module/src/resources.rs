//! A module's resource tables, as the game registers and removes them.
//!
//! - `loader_job`: what that thread runs: the
//! module's RIMS: rims (_a, _adx), its.mod or its _s.rim and _dlg.erf, then CURRENTGAME:'s
//! copy of it (or the saved state there).
//! - `add_modules_folders` / `remove_modules_folders`: / (no
//! arguments): each language folder's `modules` folder.

use tsl_resman::Kind;

/// Resource types the functions ask CExoResMan::Exists about.
pub const MOD: u16 = 2011;
pub const SAV: u16 = 2057;
pub const NWM: u16 = 2062;
pub const RIM: u16 = 3002;
pub const RSV: u16 = 3009;
pub const ERF: u16 = 9997;

/// CExoResMan as the module's resource functions use it.
pub trait Resources {
    /// CExoResMan::AddKeyTable, as AddResourceDirectory (kind 2, class 0)
    /// AddEncapsulatedResourceFile (3, the class given) and AddResourceImageFile (4, 0) call it:
    /// whether a table was registered (a missing archive isn't; a missing folder is, empty).
    fn add(&mut self, name: &str, kind: Kind, class: u32) -> bool;
    /// CExoResMan::RemoveKeyTable, as RemoveResourceDirectory (2)
    /// RemoveEncapsulatedResourceFile (3) and RemoveResourceImageFile (4) call it.
    fn remove(&mut self, name: &str, kind: Kind) -> bool;
    /// CExoResMan::Exists(CResRef(name), type, null).
    fn exists(&mut self, resref: &str, restype: u16) -> bool;
    /// The language folders, "HD0:localized\<language>" first, then each Workshop mod's
    /// "FULLPATH:..." and (with DOCMODS on) "DOCMODS:<language>"; None past the last.
    fn language_folder(&mut self, index: i32, reversed: bool) -> Option<String>;
}

/// The client's load screen around AddModuleResources, and the resource loader thread.
pub trait ModuleLoad: Resources {
    fn load_step(&mut self, which: u32) -> u32;
    fn set_load_bar(&mut self, position: i32);
    fn update_screen(&mut self);
    /// Sleep(ms).
    fn sleep(&mut self, ms: u32);
    fn start_loader(&mut self, name: &str, mode: u32, current_game: u32);
    /// The loader's state byte: 1 while the job runs; 2, 3 or 4 after (`Job::state`).
    fn loader_state(&mut self) -> u8;
    /// What the job registered.
    fn loader_flags(&mut self) -> u8;
    fn set_module_resource_loaded(&mut self, flags: u8);
    /// CClientExoApp::ResetModuleResourcesLoaded.
    fn reset_module_resources_loaded(&mut self);
    /// The module's : CURRENTGAME: holds its saved state (a.sav).
    fn current_game_flag(&mut self) -> u32;
    fn set_current_game_flag(&mut self, value: u32);
}

/// The name after the alias, as AddModuleResources and RemoveModuleResources take it apart
/// (CExoString::Find(':'), then Right(length - colon - 1)).
pub fn module_part(name: &str) -> &str {
    match name.find(':') {
        Some(colon) => &name[colon + 1..],
        None => name,
    }
}

/// CSWSModule::AddModuleResources(name).
pub fn add_module_resources(h: &mut impl ModuleLoad, name: &str) {
    let mut ticks = 0i32;
    let mut position = h.load_step(0) as u8 as i32;
    let end = h.load_step(1) as u8 as i32 + position;
    // idiv: rounds toward zero.
    let step = (end - position) / 15;
    position += step;
    h.set_load_bar(position);
    h.update_screen();
    let module = module_part(name).to_string();
    h.add("CURRENTGAME:", Kind::Directory, 0);
    if h.exists(&module, SAV) {
        h.set_current_game_flag(1);
    }
    h.remove("CURRENTGAME:", Kind::Directory);
    h.add(&format!("LIPS:{module}_loc"), Kind::Encapsulated, 2);
    h.add("LIPS:localization", Kind::Encapsulated, 2);
    // The language folders' lip archives, each name once (a local CExoArrayList<CExoString>).
    let mut added: Vec<String> = Vec::new();
    let mut i = 0;
    while let Some(folder) = h.language_folder(i, false) {
        let loc = format!("{folder}\\lips\\{module}_loc");
        if !added.contains(&loc) {
            h.add(&loc, Kind::Encapsulated, 2);
            added.push(loc);
        }
        let localization = format!("{folder}\\lips\\localization");
        if !added.contains(&localization) {
            h.add(&localization, Kind::Encapsulated, 2);
            added.push(localization);
        }
        i += 1;
    }
    let current_game = h.current_game_flag();
    h.start_loader(&module, 1, current_game);
    while h.loader_state() == 1 {
        h.sleep(10);
        if position < end {
            ticks += 1;
            if ticks > 100 {
                position = if position + step < end { position + step } else { end };
                h.set_load_bar(position);
                h.update_screen();
                ticks = 0;
            }
        }
    }
    let flags = h.loader_flags();
    h.set_module_resource_loaded(flags);
    h.set_load_bar(end);
    h.update_screen();
}

/// What the loader thread's job leaves: the state byte and the flags it set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Job {
    /// 2: done, a two-part module (its _s.rim); 3: done; 4: failed.
    pub state: u8,
    /// 0x10 RIMS:<name>_a, 0x20 RIMS:<name>_adx, 8 the _s.rim, 2 the .mod, 1 CURRENTGAME:'s rim,
    /// 4 CURRENTGAME:'s saved state.
    pub flags: u8,
}

pub fn loader_job(h: &mut impl Resources, name: &str, mode: u32, current_game: u32) -> Job {
    let mut flags = 0u8;
    let mut ok = true;
    let mut two_part = false;
    let state = |ok: bool, two_part: bool| if !ok { 4 } else if !two_part { 3 } else { 2 };
    if mode == 0 {
        let rims = format!("RIMS:{name}");
        ok = h.add(&rims, Kind::Image, 0);
        return Job { state: state(ok, two_part), flags };
    }
    // The two RIMS: rims, each when the folder has it.
    for (suffix, flag) in [("_a", 0x10u8), ("_adx", 0x20)] {
        if !ok {
            break;
        }
        let rim = format!("{name}{suffix}");
        if h.exists(&rim, RIM) {
            let table = format!("RIMS:{rim}");
            ok = h.add(&table, Kind::Image, 0);
            if ok {
                flags |= flag;
            }
        }
    }
    if ok {
        h.add("MODULES:", Kind::Directory, 0);
        add_modules_folders(h);
        if !h.exists(name, MOD) {
            let s = format!("{name}_s");
            if h.exists(&s, RIM) {
                ok = false;
                let mut i = 0;
                while let Some(folder) = h.language_folder(i, false) {
                    ok = h.add(&format!("{folder}\\modules\\{s}"), Kind::Image, 0);
                    if ok {
                        break;
                    }
                    i += 1;
                }
                if !ok {
                    let table = format!("MODULES:{s}");
                    ok = h.add(&table, Kind::Image, 0);
                }
                if ok {
                    two_part = true;
                    flags |= 8;
                }
            }
            let dlg = format!("MODULES:{name}_dlg");
            h.add(&dlg, Kind::Encapsulated, 2);
            let mut i = 0;
            while let Some(folder) = h.language_folder(i, false) {
                h.add(&format!("{folder}\\modules\\{name}_dlg"), Kind::Encapsulated, 2);
                i += 1;
            }
        } else {
            let table = format!("MODULES:{name}");
            ok = h.add(&table, Kind::Encapsulated, 2);
            let mut i = 0;
            while let Some(folder) = h.language_folder(i, false) {
                ok |= h.add(&format!("{folder}\\modules\\{name}"), Kind::Encapsulated, 2);
                i += 1;
            }
            if ok {
                flags |= 2;
            }
        }
        remove_modules_folders(h);
        h.remove("MODULES:", Kind::Directory);
    }
    let table = format!("CURRENTGAME:{name}");
    if current_game == 0 {
        if ok {
            h.add("CURRENTGAME:", Kind::Directory, 0);
            if h.exists(name, RSV) || h.exists(name, RIM) {
                ok = h.add(&table, Kind::Image, 0);
                if ok {
                    flags |= 1;
                }
            }
            h.remove("CURRENTGAME:", Kind::Directory);
        }
    } else {
        ok = h.add(&table, Kind::Encapsulated, 2);
        if ok {
            flags |= 4;
        }
    }
    Job { state: state(ok, two_part), flags }
}

/// CSWSModule::RemoveModuleResources(name).
pub fn remove_module_resources(h: &mut impl ModuleLoad, name: &str) {
    h.remove(name, Kind::Encapsulated);
    let module = module_part(name).to_string();
    let current = format!("CURRENTGAME:{module}");
    h.add("CURRENTGAME:", Kind::Directory, 0);
    h.remove(&current, Kind::Image);
    h.remove(&current, Kind::Encapsulated);
    h.remove("CURRENTGAME:", Kind::Directory);
    h.add("MODULES:", Kind::Directory, 0);
    add_modules_folders(h);
    if h.exists(&module, MOD) {
        h.remove(&format!("MODULES:{module}"), Kind::Encapsulated);
        let mut i = 0;
        while let Some(folder) = h.language_folder(i, false) {
            h.remove(&format!("{folder}\\modules\\{module}"), Kind::Encapsulated);
            i += 1;
        }
    } else {
        if h.exists(&format!("{module}_dlg"), ERF) {
            h.remove(&format!("MODULES:{module}_dlg"), Kind::Encapsulated);
            let mut i = 0;
            while let Some(folder) = h.language_folder(i, false) {
                h.remove(&format!("{folder}\\modules\\{module}_dlg"), Kind::Encapsulated);
                i += 1;
            }
        }
        if h.exists(&format!("{module}_s"), RIM) {
            h.remove(&format!("MODULES:{module}_s"), Kind::Image);
            let mut i = 0;
            while let Some(folder) = h.language_folder(i, false) {
                h.remove(&format!("{folder}\\modules\\{module}_s"), Kind::Image);
                i += 1;
            }
        }
    }
    h.remove("MODULES:", Kind::Directory);
    remove_modules_folders(h);
    h.remove(&format!("LIPS:{module}_loc"), Kind::Encapsulated);
    h.remove("LIPS:localization", Kind::Encapsulated);
    let mut i = 0;
    while let Some(folder) = h.language_folder(i, false) {
        h.remove(&format!("{folder}\\lips\\{module}_loc"), Kind::Encapsulated);
        h.remove(&format!("{folder}\\lips\\localization"), Kind::Encapsulated);
        i += 1;
    }
    if h.exists(&format!("{module}_a"), RIM) {
        h.remove(&format!("RIMS:{module}_a"), Kind::Image);
    }
    if h.exists(&format!("{module}_adx"), RIM) {
        h.remove(&format!("RIMS:{module}_adx"), Kind::Image);
    }
    h.remove("HD0:players", Kind::Encapsulated);
    h.reset_module_resources_loaded();
}

/// : each language folder's `modules` folder as a directory table.
pub fn add_modules_folders(h: &mut (impl Resources + ?Sized)) {
    let mut i = 0;
    while let Some(folder) = h.language_folder(i, false) {
        h.add(&format!("{folder}\\modules"), Kind::Directory, 0);
        i += 1;
    }
}

/// : the reverse.
pub fn remove_modules_folders(h: &mut (impl Resources + ?Sized)) {
    let mut i = 0;
    while let Some(folder) = h.language_folder(i, false) {
        h.remove(&format!("{folder}\\modules"), Kind::Directory);
        i += 1;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    Add { name: String, kind: Kind, class: u32, result: bool },
    Remove { name: String, kind: Kind, result: bool },
    Exists { resref: String, restype: u16, result: bool },
}

impl std::fmt::Display for Call {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Call::Add { name, kind, class, result } => write!(f, "add {name:?} kind {} class {class} -> {}", *kind as u32, *result as u8),
            Call::Remove { name, kind, result } => write!(f, "remove {name:?} kind {} -> {}", *kind as u32, *result as u8),
            Call::Exists { resref, restype, result } => write!(f, "exists {resref:?} type {restype} -> {}", *result as u8),
        }
    }
}

/// A `Resources` that answers from the calls the game made, in order, and notes where the Rust
/// asks for something else: the shadow check of these functions. The language folders and the
/// loader are the host's (`languages`, and what the job left).
pub struct Replay<'a> {
    pub calls: &'a [Call],
    pub at: usize,
    pub languages: Vec<String>,
    pub differences: Vec<String>,
    /// AddModuleResources' view of the rest: the loader's job as the game left it, the module's
    /// before the call, and what the Rust asked of them.
    pub job: Job,
    pub current_game: u32,
    pub started: Option<(String, u32, u32)>,
    pub resource_loaded: Option<u8>,
    pub reset_resources_loaded: bool,
    /// The job's state read as 1 (busy) after the game's call: noted once, and the wait ends.
    busy_noted: bool,
}

impl<'a> Replay<'a> {
    pub fn new(calls: &'a [Call], languages: Vec<String>) -> Replay<'a> {
        Replay {
            calls,
            at: 0,
            languages,
            differences: Vec::new(),
            job: Job::default(),
            current_game: 0,
            started: None,
            resource_loaded: None,
            reset_resources_loaded: false,
            busy_noted: false,
        }
    }

    fn next(&mut self, want: Call) -> bool {
        let got = self.calls.get(self.at).cloned();
        self.at += 1;
        match got {
            Some(got) => {
                let same = match (&got, &want) {
                    (Call::Add { name: a, kind: k, class: c, .. }, Call::Add { name: b, kind: l, class: d, .. }) => a.eq_ignore_ascii_case(b) && k == l && c == d,
                    (Call::Remove { name: a, kind: k, .. }, Call::Remove { name: b, kind: l, .. }) => a.eq_ignore_ascii_case(b) && k == l,
                    (Call::Exists { resref: a, restype: t, .. }, Call::Exists { resref: b, restype: u, .. }) => a.eq_ignore_ascii_case(b) && t == u,
                    _ => false,
                };
                if !same {
                    self.differences.push(format!("call {}: game {got}, rust {want}", self.at));
                }
                match got {
                    Call::Add { result, .. } | Call::Remove { result, .. } | Call::Exists { result, .. } => result,
                }
            }
            None => {
                self.differences.push(format!("call {}: the game made no more calls, rust {want}", self.at));
                false
            }
        }
    }

    /// The differences, with the calls the game made that the Rust didn't.
    pub fn finish(mut self) -> Vec<String> {
        if self.at < self.calls.len() {
            let rest: Vec<String> = self.calls[self.at..].iter().map(|c| c.to_string()).collect();
            self.differences.push(format!("the game made {} more calls: {}", rest.len(), rest.join("; ")));
        }
        self.differences
    }
}

impl Resources for Replay<'_> {
    fn add(&mut self, name: &str, kind: Kind, class: u32) -> bool {
        self.next(Call::Add { name: name.into(), kind, class, result: false })
    }

    fn remove(&mut self, name: &str, kind: Kind) -> bool {
        self.next(Call::Remove { name: name.into(), kind, result: false })
    }

    fn exists(&mut self, resref: &str, restype: u16) -> bool {
        self.next(Call::Exists { resref: resref.into(), restype, result: false })
    }

    fn language_folder(&mut self, index: i32, reversed: bool) -> Option<String> {
        let n = self.languages.len() as i32;
        let i = if reversed { n - 1 - index } else { index };
        (0..n).contains(&i).then(|| self.languages[i as usize].clone())
    }
}

impl ModuleLoad for Replay<'_> {
    fn load_step(&mut self, _which: u32) -> u32 {
        0
    }

    fn set_load_bar(&mut self, _position: i32) {}

    fn update_screen(&mut self) {}

    fn sleep(&mut self, _ms: u32) {}

    fn start_loader(&mut self, name: &str, mode: u32, current_game: u32) {
        self.started = Some((name.to_string(), mode, current_game));
    }

    /// The job's state as the game left it. The game's own wait ended before its call
    /// returned, so a 1 read after it is another job's: the replay can't wait on it (nothing
    /// changes it here and `sleep` is no wait), so it notes a difference once and answers 0,
    /// which ends AddModuleResources' wait loop.
    fn loader_state(&mut self) -> u8 {
        if self.job.state == 1 {
            if !self.busy_noted {
                self.busy_noted = true;
                self.differences.push("the loader's state read after the call is 1 (a job running): not the one the game waited for".into());
            }
            return 0;
        }
        self.job.state
    }

    fn loader_flags(&mut self) -> u8 {
        self.job.flags
    }

    fn set_module_resource_loaded(&mut self, flags: u8) {
        self.resource_loaded = Some(flags);
    }

    fn reset_module_resources_loaded(&mut self) {
        self.reset_resources_loaded = true;
    }

    fn current_game_flag(&mut self) -> u32 {
        self.current_game
    }

    fn set_current_game_flag(&mut self, value: u32) {
        self.current_game = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_loader_state_ends_the_replayed_wait() {
        let run = |state: u8| {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut replay = Replay::new(&[], vec![r"HD0:localized\english".into()]);
                replay.job = Job { state, flags: 3 };
                add_module_resources(&mut replay, "CURRENTGAME:201tel");
                let _ = tx.send((replay.resource_loaded, replay.finish()));
            });
            rx.recv_timeout(std::time::Duration::from_secs(10)).expect("the replayed wait loop ended")
        };
        let (loaded, d) = run(1);
        assert_eq!(loaded, Some(3));
        assert_eq!(d.iter().filter(|d| d.contains("state read after the call is 1")).count(), 1, "{d:?}");
        let (loaded, d) = run(3);
        assert_eq!(loaded, Some(3));
        assert!(!d.iter().any(|d| d.contains("state read after the call")), "{d:?}");
    }

    #[test]
    fn remove_module_resources_unregisters_localized_dlg_and_loader_job_respects_failure() {
        #[derive(Default)]
        struct Mock {
            languages: Vec<String>,
            present: Vec<(String, u16)>,
            fail_adds: Vec<String>,
            removed: Vec<String>,
            added: Vec<(String, Kind)>,
        }
        impl Resources for Mock {
            fn add(&mut self, name: &str, kind: Kind, _: u32) -> bool {
                self.added.push((name.into(), kind));
                !self.fail_adds.iter().any(|f| f.eq_ignore_ascii_case(name))
            }
            fn remove(&mut self, name: &str, _: Kind) -> bool {
                self.removed.push(name.into());
                true
            }
            fn exists(&mut self, resref: &str, restype: u16) -> bool {
                self.present.iter().any(|(r, t)| r.eq_ignore_ascii_case(resref) && *t == restype)
            }
            fn language_folder(&mut self, index: i32, reversed: bool) -> Option<String> {
                let n = self.languages.len() as i32;
                let i = if reversed { n - 1 - index } else { index };
                (0..n).contains(&i).then(|| self.languages[i as usize].clone())
            }
        }
        impl ModuleLoad for Mock {
            fn load_step(&mut self, _: u32) -> u32 { 0 }
            fn set_load_bar(&mut self, _: i32) {}
            fn update_screen(&mut self) {}
            fn sleep(&mut self, _: u32) {}
            fn start_loader(&mut self, _: &str, _: u32, _: u32) {}
            fn loader_state(&mut self) -> u8 { 3 }
            fn loader_flags(&mut self) -> u8 { 0 }
            fn set_module_resource_loaded(&mut self, _: u8) {}
            fn reset_module_resources_loaded(&mut self) {}
            fn current_game_flag(&mut self) -> u32 { 0 }
            fn set_current_game_flag(&mut self, _: u32) {}
        }

        // Removing a rim module with a localized/Workshop _dlg.erf must remove {folder}\modules\{module}_dlg.
        let mut m = Mock {
            languages: vec![r"FULLPATH:C:\workshop\tslrcm".into()],
            present: vec![("401dxn_dlg".into(), ERF), ("401dxn_s".into(), RIM)],
            ..Mock::default()
        };
        remove_module_resources(&mut m, "CURRENTGAME:401dxn");
        assert!(
            m.removed.iter().any(|r| r == r"FULLPATH:C:\workshop\tslrcm\modules\401dxn_dlg"),
            "localized _dlg archive must be removed: {:?}",
            m.removed
        );

        // When current_game == 0 and a _s.rim add fails, loader_job must NOT fall back to loading
        // CURRENTGAME:{name} as an Encapsulated saved-state archive.
        let mut m = Mock {
            present: vec![("401dxn_s".into(), RIM)],
            fail_adds: vec!["MODULES:401dxn_s".into()],
            ..Mock::default()
        };
        let job = loader_job(&mut m, "401dxn", 1, 0);
        assert_eq!(job.state, 4);
        assert!(!m.added.iter().any(|(n, k)| n == "CURRENTGAME:401dxn" && *k == Kind::Encapsulated), "{:?}", m.added);
    }
}
