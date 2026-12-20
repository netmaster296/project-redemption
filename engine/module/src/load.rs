//! A module's file found and handed to the copy into CURRENTGAME:, as the server does it before
//! the module is made.
//!
//! - `resolve_file_name`: CExoAliasListInternal::ResolveFileName (under
//! CExoAliasList::ResolveFileName ): "" for a name without an alias (no ':' after its
//! first character), else the alias's path, the rest (a '\' right after the ':' skipped) and
//! for a type with an extension, '.' and the extension.

use std::fmt;

use tsl_resman::Kind;

use crate::resources::{Call, MOD, NWM, RIM, RSV, SAV};

/// No type yet and GetResourceExtension's "none".
pub const NO_TYPE: u16 = 0xffff;
/// Estimated save size defaults: GAMEINPROGRESS: empty, and a file that doesn't open (or a
/// module that isn't a saved state).
pub const EMPTY_ESTIMATE: u32 = 0x0039_3870;
pub const UNOPENED_SIZE: u32 = 0x0026_25a0;
/// The load state's kind (+4) for a saved state and for a module's own file.
pub const KIND_SAVED: u32 = 3;
pub const KIND_FILE: u32 = 1;

/// Whether a type is a saved state's (.sav, .rsv): the load state's kind 3.
pub fn is_saved_state(restype: u16) -> bool {
    restype == SAV || restype == RSV
}

/// The aliases and file names as CExoAliasList and CExoBase know them.
pub trait Aliases {
    /// CExoAliasList::GetAliasPath(alias, 0): the folder an alias stands for, with its trailing
    /// '\' ("" for an alias the list doesn't have).
    fn alias_path(&mut self, alias: &str) -> String;
    /// CExoBase::GetResourceExtension(type): "" for a type with none (0xffff).
    fn resource_extension(&mut self, restype: u16) -> String {
        tsl_formats::ResType(restype).extension().unwrap_or("").to_string()
    }
    /// CExoBase::GetResTypeFromExtension(ext): 0xffff for none.
    fn restype_from_extension(&mut self, ext: &str) -> u16 {
        tsl_formats::ResType::from_extension(ext).map_or(NO_TYPE, |t| t.0)
    }
}

/// CExoAliasListInternal::ResolveFileName(name, type).
pub fn resolve_file_name(h: &mut (impl Aliases + ?Sized), name: &str, restype: u16) -> String {
    let bytes = name.as_bytes();
    // CExoString::Find(':', 0), then `jg`: an alias of at least one character.
    let colon = match bytes.iter().position(|&b| b == b':') {
        Some(c) if c > 0 => c,
        _ => return String::new(),
    };
    let mut skip = colon;
    if bytes.get(colon + 1) == Some(&b'\\') {
        skip += 1;
    }
    let ext = h.resource_extension(restype);
    let rest = String::from_utf8_lossy(&bytes[skip + 1..]).into_owned();
    let folder = h.alias_path(&String::from_utf8_lossy(&bytes[..colon]));
    if ext.is_empty() { format!("{folder}{rest}") } else { format!("{folder}{rest}.{ext}") }
}

/// What LoadModule asks of the server, the resource manager and the file system.
pub trait Load: Aliases {
    /// CServerExoAppInternal::GetModule: a module is loaded.
    fn has_module(&mut self) -> bool;
    /// = 1 (written only when it isn't 1).
    fn set_loading(&mut self);
    /// CServerExoAppInternal::UnloadModule.
    fn unload_module(&mut self);
    /// CExoResMan::CreateDirectory2(alias): CreateDirectoryA on the resolved folder; false
    /// when it fails (the folder is there) or the alias resolves to nothing.
    fn create_directory(&mut self, alias: &str) -> bool;
    /// CExoResMan::CleanDirectory(alias, 1, 1).
    fn clean_directory(&mut self, alias: &str);
    /// CServerExoAppInternal::IncludeModuleInSave(name): modulesave.2da's includeinsave.
    fn include_module_in_save(&mut self, name: &str) -> bool;
    /// The party table's (AddGameInProgress' counter).
    fn game_in_progress(&mut self) -> i32;
    fn set_game_in_progress(&mut self, count: i32);
    /// CExoResMan::AddResourceDirectory / RemoveResourceDirectory.
    fn add_resource_directory(&mut self, alias: &str);
    fn remove_resource_directory(&mut self, alias: &str);
    /// CExoResMan::Exists(CResRef(name), type, null).
    fn exists(&mut self, resref: &str, restype: u16) -> bool;
    fn add_modules_folders(&mut self);
    fn remove_modules_folders(&mut self);
    /// : the language folders; None past the last.
    fn language_folder(&mut self, index: i32, reversed: bool) -> Option<String>;
    /// new CExoFile(name, type, "rb") (fopen of the resolved name), FileOpened, deleted.
    fn file_opens(&mut self, name: &str, restype: u16) -> bool;
    /// new CExoFile(name, type, "rb"), GetSize, deleted.
    fn file_size(&mut self, name: &str, restype: u16) -> i32;
    /// CExoBaseInternal::GetDirectoryList(alias, 0xffff, 0, 0): the folder's file names.
    fn directory_list(&mut self, alias: &str) -> Vec<String>;
    /// the estimated save size.
    fn set_estimated_save_size(&mut self, value: u32);
    /// CExoResMan::GetFreeDiskSpace(alias, &free): None when it answers 0.
    fn free_disk_space(&mut self, alias: &str) -> Option<u64>;
    /// CSWSMessage::SendServerToPlayerSaveLoad_Status(player, a, b).
    fn send_save_load_status(&mut self, player: u32, a: u32, b: u32);
    fn set_load_target(&mut self, name: &str, source: &str, destination: &str, restype: u16);
    /// The load state's +0 = 1, +4 = kind, = 1, = 0, then (the
    /// client told the load started).
    fn start_load(&mut self, kind: u32);
    /// The load state's +8 = 0, = 0 and = the name again.
    fn reset_load_bar(&mut self, name: &str);
}

/// CSWPartyTable::AddGameInProgress.
pub fn add_game_in_progress(h: &mut (impl Load + ?Sized)) {
    let n = h.game_in_progress();
    if n == 0 {
        h.add_resource_directory("GAMEINPROGRESS:");
    }
    h.set_game_in_progress(n.wrapping_add(1));
}

/// CSWPartyTable::RemoveGameInProgress.
pub fn remove_game_in_progress(h: &mut (impl Load + ?Sized)) {
    let n = h.game_in_progress().wrapping_sub(1);
    h.set_game_in_progress(n);
    if n == 0 {
        h.remove_resource_directory("GAMEINPROGRESS:");
    }
}

/// CServerExoAppInternal::SetEstimatedSaveSize(path, type) (the path unused).
pub fn set_estimated_save_size(h: &mut (impl Load + ?Sized), restype: u16) {
    let files = h.directory_list("GAMEINPROGRESS:");
    if files.is_empty() {
        h.set_estimated_save_size(EMPTY_ESTIMATE);
        return;
    }
    let mut total = 0u32;
    for file in &files {
        let bytes = file.as_bytes();
        // Left(strlen - 4) and Right(3): CExoString's clamp to the string.
        let base = String::from_utf8_lossy(&bytes[..bytes.len().saturating_sub(4)]).into_owned();
        let ext = String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(3)..]).into_owned();
        let path = format!("GAMEINPROGRESS:{base}");
        let t = h.restype_from_extension(&ext);
        if h.file_opens(&path, t) {
            total = total.wrapping_add(h.file_size(&path, t) as u32);
        } else {
            total = total.wrapping_add(UNOPENED_SIZE);
        }
    }
    if !is_saved_state(restype) {
        total = total.wrapping_add(UNOPENED_SIZE);
    }
    h.set_estimated_save_size(total.wrapping_mul(10) / 9);
}

/// Where LoadModule found the module and what it handed the copy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// The module's name (after the first '\'): the load state's.
    pub name: String,
    /// The source resolved and as found (what SetEstimatedSaveSize and the size check
    /// open).
    pub source: String,
    pub found_as: String,
    /// The destination in CURRENTGAME:, resolved.
    pub destination: String,
    /// The type found, NO_TYPE for none.
    pub restype: u16,
}

struct Found {
    destination: String,
    source: String,
    found_as: String,
    restype: u16,
}

impl Found {
    /// A find: the source and the destination resolved, the type kept, the save size estimated.
    fn take(&mut self, h: &mut (impl Load + ?Sized), from: String, restype: u16) {
        self.source = resolve_file_name(h, &from, restype);
        self.found_as = from;
        self.destination = resolve_file_name(h, &self.destination, restype);
        self.restype = restype;
        set_estimated_save_size(h, restype);
    }

    fn none(&self) -> bool {
        self.restype == NO_TYPE
    }
}

/// CServerExoAppInternal::LoadModule(name, player): 1, or 0 when the module's file isn't found
/// or doesn't fit CURRENTGAME:'s disk. The target is what was found (also on a 0 for the disk).
pub fn load_module(h: &mut (impl Load + ?Sized), name: &str, player: u32) -> (u32, Target) {
    let had_module = h.has_module();
    h.set_loading();
    if had_module {
        h.unload_module();
    }
    if !h.create_directory("CURRENTGAME:") {
        h.clean_directory("CURRENTGAME:");
    }
    // : the name after its first '\' (Right(strlen - index - 1)).
    let module = match name.find('\\') {
        None => name.to_string(),
        Some(i) => name[i + 1..].to_string(),
    };
    let mut f = Found { destination: format!("CURRENTGAME:{module}"), source: String::new(), found_as: String::new(), restype: NO_TYPE };
    if h.include_module_in_save(name) {
        add_game_in_progress(h);
        for t in [RSV, SAV] {
            if f.none() && h.exists(name, t) {
                f.take(h, format!("GAMEINPROGRESS:{name}"), t);
            }
        }
        remove_game_in_progress(h);
    }
    if f.none() {
        h.add_resource_directory("NWMFILES:");
        if h.exists(name, NWM) {
            f.take(h, format!("NWMFILES:{name}"), NWM);
        }
        h.remove_resource_directory("NWMFILES:");
    }
    if f.none() {
        h.add_resource_directory("MODULES:");
        h.add_modules_folders();
        for t in [MOD, RIM] {
            if f.none() && h.exists(name, t) {
                // The language folders last first: the first whose modules\<name> opens.
                let mut from = None;
                let mut i = 0;
                while let Some(folder) = h.language_folder(i, true) {
                    let path = format!("{folder}\\modules\\{name}");
                    if h.file_opens(&path, t) {
                        from = Some(path);
                        break;
                    }
                    i += 1;
                }
                f.take(h, from.unwrap_or_else(|| format!("MODULES:{name}")), t);
            }
        }
        h.remove_resource_directory("MODULES:");
        h.remove_modules_folders();
    }
    let target = Target { name: module.clone(), source: f.source.clone(), found_as: f.found_as.clone(), destination: f.destination.clone(), restype: f.restype };
    if f.none() {
        h.send_save_load_status(player, 1, 3);
        return (0, target);
    }
    if let Some(free) = h.free_disk_space("CURRENTGAME:") {
        // CExoFile::GetSize's int, sign-extended (cdq), against the free bytes unsigned.
        let size = h.file_size(&f.found_as, f.restype) as i64 as u64;
        if size > free {
            h.send_save_load_status(player, 1, 1);
            return (0, target);
        }
    }
    h.set_load_target(&module, &f.source, &f.destination, f.restype);
    h.start_load(if is_saved_state(f.restype) { KIND_SAVED } else { KIND_FILE });
    h.reset_load_bar(&module);
    (1, target)
}

// --- the copy ---------------------------------------------------------------------------------------

/// What asks of Windows.
pub trait Copy {
    /// CopyFileA(from, to, FALSE): false when it fails.
    fn copy_file(&mut self, from: &str, to: &str) -> bool;
    /// GetLastError (its answer unused).
    fn last_error(&mut self) {}
    /// GetFileAttributesA(path): INVALID_FILE_ATTRIBUTES (all bits) for a missing file.
    fn file_attributes(&mut self, path: &str) -> u32;
    /// SetFileAttributesA(path, attributes).
    fn set_file_attributes(&mut self, path: &str, attributes: u32);
}

/// FILE_ATTRIBUTE_READONLY and FILE_ATTRIBUTE_NORMAL.
pub const READ_ONLY: u32 = 1;
pub const NORMAL: u32 = 0x80;

/// : the module's file copied into CURRENTGAME:.
pub fn copy_module_file(h: &mut impl Copy, from: &str, to: &str) -> u32 {
    if !h.copy_file(from, to) {
        h.last_error();
        return 0;
    }
    if h.file_attributes(to) & READ_ONLY != 0 {
        h.set_file_attributes(to, NORMAL);
    }
    1
}

// --- the hosts that answer from given facts -----------------------------------------------------------

/// A step `Script` and `Replay` record: what the game's function would have done, in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Loading,
    Unload,
    Created(String, bool),
    Cleaned(String),
    Included(String, bool),
    GameInProgress(i32),
    AddDirectory(String),
    RemoveDirectory(String),
    Exists(String, u16, bool),
    FoldersAdded,
    FoldersRemoved,
    Opened(String, u16, bool),
    Estimated(u32),
    Status(u32, u32, u32),
    Target(String, String, String, u16),
    Started(u32),
    BarReset(String),
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Step::Loading => write!(f, "= 1"),
            Step::Unload => write!(f, "UnloadModule"),
            Step::Created(a, r) => write!(f, "CreateDirectory2({a}) -> {}", *r as u8),
            Step::Cleaned(a) => write!(f, "CleanDirectory({a}, 1, 1)"),
            Step::Included(n, r) => write!(f, "IncludeModuleInSave({n}) -> {}", *r as u8),
            Step::GameInProgress(n) => write!(f, "party table = {n}"),
            Step::AddDirectory(a) => write!(f, "AddResourceDirectory({a})"),
            Step::RemoveDirectory(a) => write!(f, "RemoveResourceDirectory({a})"),
            Step::Exists(r, t, x) => write!(f, "Exists({r}, {t}) -> {}", *x as u8),
            Step::FoldersAdded => write!(f, "add_modules_folders"),
            Step::FoldersRemoved => write!(f, "remove_modules_folders"),
            Step::Opened(p, t, x) => write!(f, "CExoFile({p}, {t}) opened {}", *x as u8),
            Step::Estimated(v) => write!(f, "estimate = {v}"),
            Step::Status(p, a, b) => write!(f, "SaveLoad_Status({p:#x}, {a}, {b})"),
            Step::Target(n, s, d, t) => write!(f, "load state {n:?} {s:?} -> {d:?} type {t}"),
            Step::Started(k) => write!(f, "load started, kind {k}"),
            Step::BarReset(n) => write!(f, "load bar reset, {n:?}"),
        }
    }
}

/// The file system and server LoadModule finds, as plain facts.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub has_module: bool,
    /// CreateDirectory2's answer (false: CURRENTGAME: was there).
    pub created: bool,
    pub included: bool,
    pub game_in_progress: i32,
    /// Alias -> folder (with its trailing '\').
    pub aliases: Vec<(String, String)>,
    /// The language folders lists, in its order (not reversed).
    pub languages: Vec<String>,
    /// The resources Exists finds, once their folder is added: (folder alias with its ':',
    /// resref, type). MODULES: holds what the language folders' modules folders do too.
    pub resources: Vec<(String, String, u16)>,
    /// Files that open, by resolved path, with their sizes.
    pub files: Vec<(String, i32)>,
    /// GAMEINPROGRESS:'s file names.
    pub game_in_progress_files: Vec<String>,
    pub free: Option<u64>,
}

/// A host answering from `Facts`, recording every step: the order of operations the tests pin.
#[derive(Clone, Debug, Default)]
pub struct Script {
    pub facts: Facts,
    /// The resource directories added and not removed yet.
    pub added: Vec<String>,
    pub steps: Vec<Step>,
}

impl Script {
    pub fn new(facts: Facts) -> Script {
        Script { facts, added: Vec::new(), steps: Vec::new() }
    }
}

impl Aliases for Script {
    fn alias_path(&mut self, alias: &str) -> String {
        self.facts.aliases.iter().find(|(a, _)| a.eq_ignore_ascii_case(alias)).map(|(_, p)| p.clone()).unwrap_or_default()
    }
}

impl Load for Script {
    fn has_module(&mut self) -> bool {
        self.facts.has_module
    }
    fn set_loading(&mut self) {
        self.steps.push(Step::Loading);
    }
    fn unload_module(&mut self) {
        self.steps.push(Step::Unload);
    }
    fn create_directory(&mut self, alias: &str) -> bool {
        self.steps.push(Step::Created(alias.into(), self.facts.created));
        self.facts.created
    }
    fn clean_directory(&mut self, alias: &str) {
        self.steps.push(Step::Cleaned(alias.into()));
    }
    fn include_module_in_save(&mut self, name: &str) -> bool {
        self.steps.push(Step::Included(name.into(), self.facts.included));
        self.facts.included
    }
    fn game_in_progress(&mut self) -> i32 {
        self.facts.game_in_progress
    }
    fn set_game_in_progress(&mut self, count: i32) {
        self.facts.game_in_progress = count;
        self.steps.push(Step::GameInProgress(count));
    }
    fn add_resource_directory(&mut self, alias: &str) {
        self.added.push(alias.to_string());
        self.steps.push(Step::AddDirectory(alias.into()));
    }
    fn remove_resource_directory(&mut self, alias: &str) {
        self.added.retain(|a| !a.eq_ignore_ascii_case(alias));
        self.steps.push(Step::RemoveDirectory(alias.into()));
    }
    fn exists(&mut self, resref: &str, restype: u16) -> bool {
        let resref: String = resref.chars().take(16).collect();
        let found = self.facts.resources.iter().any(|(folder, r, t)| *t == restype && r.eq_ignore_ascii_case(&resref) && self.added.iter().any(|a| a.eq_ignore_ascii_case(folder)));
        self.steps.push(Step::Exists(resref, restype, found));
        found
    }
    fn add_modules_folders(&mut self) {
        self.steps.push(Step::FoldersAdded);
    }
    fn remove_modules_folders(&mut self) {
        self.steps.push(Step::FoldersRemoved);
    }
    fn language_folder(&mut self, index: i32, reversed: bool) -> Option<String> {
        let n = self.facts.languages.len() as i32;
        let i = if reversed { n - 1 - index } else { index };
        (0..n).contains(&i).then(|| self.facts.languages[i as usize].clone())
    }
    fn file_opens(&mut self, name: &str, restype: u16) -> bool {
        let path = resolve_file_name(self, name, restype);
        let opens = self.facts.files.iter().any(|(p, _)| p.eq_ignore_ascii_case(&path));
        self.steps.push(Step::Opened(name.into(), restype, opens));
        opens
    }
    fn file_size(&mut self, name: &str, restype: u16) -> i32 {
        let path = resolve_file_name(self, name, restype);
        self.facts.files.iter().find(|(p, _)| p.eq_ignore_ascii_case(&path)).map_or(0, |f| f.1)
    }
    fn directory_list(&mut self, _alias: &str) -> Vec<String> {
        self.facts.game_in_progress_files.clone()
    }
    fn set_estimated_save_size(&mut self, value: u32) {
        self.steps.push(Step::Estimated(value));
    }
    fn free_disk_space(&mut self, _alias: &str) -> Option<u64> {
        self.facts.free
    }
    fn send_save_load_status(&mut self, player: u32, a: u32, b: u32) {
        self.steps.push(Step::Status(player, a, b));
    }
    fn set_load_target(&mut self, name: &str, source: &str, destination: &str, restype: u16) {
        self.steps.push(Step::Target(name.into(), source.into(), destination.into(), restype));
    }
    fn start_load(&mut self, kind: u32) {
        self.steps.push(Step::Started(kind));
    }
    fn reset_load_bar(&mut self, name: &str) {
        self.steps.push(Step::BarReset(name.into()));
    }
}

/// One event the runtime records while the game's LoadModule runs: a resource manager call it made
/// itself, or a hooked function it called (whose own calls aren't LoadModule's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Res(Call),
    Unload,
    FoldersAdd,
    FoldersRemove,
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Event::Res(c) => c.fmt(f),
            Event::Unload => f.write_str("UnloadModule"),
            Event::FoldersAdd => f.write_str("add_modules_folders"),
            Event::FoldersRemove => f.write_str("remove_modules_folders"),
        }
    }
}

/// What a `Replay` asks the host for that the recording doesn't hold (the queries LoadModule
/// makes of functions the runtime doesn't hook): the runtime answers them after the game's call, from
/// the alias list, the files and modulesave.2da, which LoadModule doesn't change.
pub trait Lookups: Aliases {
    fn create_directory(&mut self, alias: &str) -> Option<bool>;
    fn include_module_in_save(&mut self, name: &str) -> bool;
    fn file_opens(&mut self, path: &str) -> bool;
    fn file_size(&mut self, path: &str) -> i32;
    fn directory_list(&mut self, alias: &str) -> Vec<String>;
    fn free_disk_space(&mut self, alias: &str) -> Option<u64>;
}

/// A `Load` that answers the resource manager's calls from what the game made, in order, and
/// notes where the Rust asks for something else: LoadModule's shadow. The rest is `lookups`'s;
/// what the function leaves (the status, the load state, the estimate) is kept to compare.
pub struct Replay<'a, L: Lookups> {
    pub events: &'a [Event],
    pub at: usize,
    pub lookups: L,
    pub has_module: bool,
    pub game_in_progress: i32,
    pub languages: Vec<String>,
    pub differences: Vec<String>,
    pub steps: Vec<Step>,
    /// CreateDirectory2 couldn't be answered (the folder's state before the call is unknown).
    pub created_unknown: bool,
}

impl<'a, L: Lookups> Replay<'a, L> {
    pub fn new(events: &'a [Event], lookups: L, languages: Vec<String>) -> Replay<'a, L> {
        Replay { events, at: 0, lookups, has_module: false, game_in_progress: 0, languages, differences: Vec::new(), steps: Vec::new(), created_unknown: false }
    }

    fn next(&mut self, want: Event) -> Option<Event> {
        let got = self.events.get(self.at).cloned();
        self.at += 1;
        let same = match (&got, &want) {
            (Some(Event::Res(Call::Add { name: a, kind: k, class: c, .. })), Event::Res(Call::Add { name: b, kind: l, class: d, .. })) => a.eq_ignore_ascii_case(b) && k == l && c == d,
            (Some(Event::Res(Call::Remove { name: a, kind: k, .. })), Event::Res(Call::Remove { name: b, kind: l, .. })) => a.eq_ignore_ascii_case(b) && k == l,
            (Some(Event::Res(Call::Exists { resref: a, restype: t, .. })), Event::Res(Call::Exists { resref: b, restype: u, .. })) => a.eq_ignore_ascii_case(b) && t == u,
            (Some(a), b) => a == b,
            (None, _) => false,
        };
        if !same {
            match &got {
                Some(g) => self.differences.push(format!("event {}: game {g}, rust {want}", self.at)),
                None => self.differences.push(format!("event {}: the game made no more, rust {want}", self.at)),
            }
        }
        got
    }

    /// The differences, with the events the game had that the Rust didn't.
    pub fn finish(mut self) -> (Vec<String>, Vec<Step>) {
        if self.at < self.events.len() {
            let rest: Vec<String> = self.events[self.at..].iter().map(|e| e.to_string()).collect();
            self.differences.push(format!("the game made {} more: {}", rest.len(), rest.join("; ")));
        }
        (self.differences, self.steps)
    }
}

impl<L: Lookups> Aliases for Replay<'_, L> {
    fn alias_path(&mut self, alias: &str) -> String {
        self.lookups.alias_path(alias)
    }
    fn resource_extension(&mut self, restype: u16) -> String {
        self.lookups.resource_extension(restype)
    }
    fn restype_from_extension(&mut self, ext: &str) -> u16 {
        self.lookups.restype_from_extension(ext)
    }
}

impl<L: Lookups> Load for Replay<'_, L> {
    fn has_module(&mut self) -> bool {
        self.has_module
    }
    fn set_loading(&mut self) {
        self.steps.push(Step::Loading);
    }
    fn unload_module(&mut self) {
        self.next(Event::Unload);
        self.steps.push(Step::Unload);
    }
    fn create_directory(&mut self, alias: &str) -> bool {
        let created = self.lookups.create_directory(alias);
        self.created_unknown |= created.is_none();
        // Unknown: the module change's path (UnloadModule's NukeDirectory takes the folder).
        let created = created.unwrap_or(true);
        self.steps.push(Step::Created(alias.into(), created));
        created
    }
    fn clean_directory(&mut self, alias: &str) {
        self.steps.push(Step::Cleaned(alias.into()));
    }
    fn include_module_in_save(&mut self, name: &str) -> bool {
        let r = self.lookups.include_module_in_save(name);
        self.steps.push(Step::Included(name.into(), r));
        r
    }
    fn game_in_progress(&mut self) -> i32 {
        self.game_in_progress
    }
    fn set_game_in_progress(&mut self, count: i32) {
        self.game_in_progress = count;
        self.steps.push(Step::GameInProgress(count));
    }
    fn add_resource_directory(&mut self, alias: &str) {
        self.next(Event::Res(Call::Add { name: alias.into(), kind: Kind::Directory, class: 0, result: false }));
        self.steps.push(Step::AddDirectory(alias.into()));
    }
    fn remove_resource_directory(&mut self, alias: &str) {
        self.next(Event::Res(Call::Remove { name: alias.into(), kind: Kind::Directory, result: false }));
        self.steps.push(Step::RemoveDirectory(alias.into()));
    }
    fn exists(&mut self, resref: &str, restype: u16) -> bool {
        let resref: String = resref.chars().take(16).collect();
        let found = matches!(self.next(Event::Res(Call::Exists { resref: resref.clone(), restype, result: false })), Some(Event::Res(Call::Exists { result: true, .. })));
        self.steps.push(Step::Exists(resref, restype, found));
        found
    }
    fn add_modules_folders(&mut self) {
        self.next(Event::FoldersAdd);
        self.steps.push(Step::FoldersAdded);
    }
    fn remove_modules_folders(&mut self) {
        self.next(Event::FoldersRemove);
        self.steps.push(Step::FoldersRemoved);
    }
    fn language_folder(&mut self, index: i32, reversed: bool) -> Option<String> {
        let n = self.languages.len() as i32;
        let i = if reversed { n - 1 - index } else { index };
        (0..n).contains(&i).then(|| self.languages[i as usize].clone())
    }
    fn file_opens(&mut self, name: &str, restype: u16) -> bool {
        let path = resolve_file_name(self, name, restype);
        let opens = self.lookups.file_opens(&path);
        self.steps.push(Step::Opened(name.into(), restype, opens));
        opens
    }
    fn file_size(&mut self, name: &str, restype: u16) -> i32 {
        let path = resolve_file_name(self, name, restype);
        self.lookups.file_size(&path)
    }
    fn directory_list(&mut self, alias: &str) -> Vec<String> {
        self.lookups.directory_list(alias)
    }
    fn set_estimated_save_size(&mut self, value: u32) {
        self.steps.push(Step::Estimated(value));
    }
    fn free_disk_space(&mut self, alias: &str) -> Option<u64> {
        self.lookups.free_disk_space(alias)
    }
    fn send_save_load_status(&mut self, player: u32, a: u32, b: u32) {
        self.steps.push(Step::Status(player, a, b));
    }
    fn set_load_target(&mut self, name: &str, source: &str, destination: &str, restype: u16) {
        self.steps.push(Step::Target(name.into(), source.into(), destination.into(), restype));
    }
    fn start_load(&mut self, kind: u32) {
        self.steps.push(Step::Started(kind));
    }
    fn reset_load_bar(&mut self, name: &str) {
        self.steps.push(Step::BarReset(name.into()));
    }
}

#[cfg(test)]
mod tests;
