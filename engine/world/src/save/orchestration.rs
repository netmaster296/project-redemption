//! The save's orchestration over a save folder: tsl-module's `save_game` (CServerExoAppInternal::
//! SaveGame, : the folder named, the disk checked, made or cleaned, the screenshot) and
//! `save_steps` (the module's state, the party, the globals, savenfo.res
//! SAVEGAME.sav from the game in progress) run over tsl-world's `SavedGame`. `GameEnv::save_game`
//! (redemption save screen and its quicksave) runs both; `GameEnv::write` (`tsl save write`, F5
//! into `--save-to`) the steps alone, into a folder it was given ( "The save's
//! orchestration").
//!
//! GAMEINPROGRESS is the saved game's archive entries (`SavedGame::in_progress`), changed as the
//! steps go: the module's state and repute.fac at step, the party members' files
//! and inventory.res at (UpdateMembers, UpdateInventory), and taken in
//! FindFirstFile's order (`import_order`) into SAVEGAME.sav at the import. The folder's files are
//! written when the engine writes them: Screen.tga at SaveGame's screenshot, PARTYTABLE.res
//! GLOBALVARS.res, savenfo.res and SAVEGAME.sav at their steps; the loaded folder's other files
//! (`SavedGame::extra`) after them.
//!
//! What the standalone leaves: the client's calls (the load screen, the bar, the frames, the sound
//! mixer, the rumble, the fades), the load state's flags and messages, the camera; the module
//! states a simulation left (`SavedGame::states`) go into GAMEINPROGRESS at the module step (the
//! game wrote them when the party left those modules).

use std::path::{Path, PathBuf};

use tsl_module::save_game::{self as lift_game, SaveGame};
use tsl_module::save_steps::{self as lift, Field, InfoValues, SaveSteps, Value};

use crate::git::Resources;
use crate::loc::Talk;

use super::env::{GameEnv, forbidden};
use super::game::{Entry, GAME_FILE, GLOBALS_FILE, INFO_FILE, Nfo, PARTY_FILE, SCREEN_FILE, SavedGame, import_order, restype};
use super::gff::{F, Out, write_gff};

/// The standalone fields as tsl-world's `Out` (`id` the struct's).
pub fn out_of(fields: &[Field], id: u32) -> Out {
    let mut o = Out::new(id);
    for f in fields {
        match &f.value {
            Value::Byte(v) => o.byte(&f.label, u32::from(*v)),
            Value::Word(v) => o.word(&f.label, u32::from(*v)),
            Value::Dword(v) => o.dword(&f.label, *v),
            Value::Int(v) => o.int(&f.label, *v as u32),
            Value::Dword64(v) => o.dword64(&f.label, *v),
            Value::String(s) => o.string(&f.label, s),
            Value::ResRef(r) => {
                let mut name = [0u8; 16];
                for (d, b) in name.iter_mut().zip(r) {
                    *d = *b;
                }
                o.resref(&f.label, &name);
            }
            Value::Struct(id, fs) => o.structure(&f.label, out_of(fs, *id)),
        }
    }
    o
}

/// A string field's text (a CExoString's data: its length, then the bytes).
fn text_of(out: &Out, label: &str) -> Option<Vec<u8>> {
    match out.get(label) {
        Some(F::Data(_, d)) if d.len() >= 4 => Some(d[4..].to_vec()),
        _ => None,
    }
}

/// The values asks for, answered as a manual save of the standalone puts them:
/// what the save sets (`Nfo`: the area's name, the play time, the cheat flag, the name, the time
/// the number, the portraits) and, carried from the loaded savenfo.res, the player's name and the
/// hints (an autosave's file has no hints: 0) and the module's name. No live content.
pub struct NfoValues<'a> {
    pub nfo: &'a Nfo,
    pub old: &'a Out,
}

impl NfoValues<'_> {
    /// LASTMODULE: the updated save's module when non-empty, else carried from the loaded file.
    pub fn module(&self) -> Vec<u8> {
        if !self.nfo.last_module.is_empty() {
            self.nfo.last_module.clone()
        } else {
            text_of(self.old, "LASTMODULE").unwrap_or_default()
        }
    }
}

impl InfoValues for NfoValues<'_> {
    fn area_name(&mut self) -> Vec<u8> {
        self.nfo.area_name.clone()
    }
    fn played_seconds(&mut self) -> u32 {
        self.nfo.played
    }
    fn cheat_flags(&mut self) -> u8 {
        self.nfo.cheat
    }
    fn save_name(&mut self) -> Vec<u8> {
        self.nfo.name.clone()
    }
    fn timestamp(&mut self) -> u64 {
        self.nfo.timestamp
    }
    fn pc_name(&mut self) -> Vec<u8> {
        if !self.nfo.pc_name.is_empty() {
            self.nfo.pc_name.clone()
        } else {
            text_of(self.old, "PCNAME").unwrap_or_default()
        }
    }
    fn save_number(&mut self) -> u32 {
        self.nfo.number
    }
    fn gameplay_hint(&mut self) -> u8 {
        self.old.value("GAMEPLAYHINT").unwrap_or(0) as u8
    }
    fn story_hint(&mut self, i: u32) -> u8 {
        self.old.value(&format!("STORYHINT{i}")).unwrap_or(0) as u8
    }
    fn portraits(&mut self) -> Vec<Option<Vec<u8>>> {
        self.nfo.portraits.iter().take(3).map(|p| Some(p.as_bytes().to_vec())).collect()
    }
}

/// The values of a savenfo.res already built (the loaded file with what the save set), read back
/// for the steps: the same fields again.
struct InfoOf<'a>(&'a Out);

impl InfoValues for InfoOf<'_> {
    fn area_name(&mut self) -> Vec<u8> {
        text_of(self.0, "AREANAME").unwrap_or_default()
    }
    fn played_seconds(&mut self) -> u32 {
        self.0.value("TIMEPLAYED").unwrap_or(0)
    }
    fn cheat_flags(&mut self) -> u8 {
        self.0.value("CHEATUSED").unwrap_or(0) as u8
    }
    fn save_name(&mut self) -> Vec<u8> {
        text_of(self.0, "SAVEGAMENAME").unwrap_or_default()
    }
    fn timestamp(&mut self) -> u64 {
        match self.0.get("TIMESTAMP") {
            Some(F::Data(_, d)) if d.len() == 8 => u64::from_le_bytes(d[..8].try_into().unwrap_or([0; 8])),
            _ => 0,
        }
    }
    fn pc_name(&mut self) -> Vec<u8> {
        text_of(self.0, "PCNAME").unwrap_or_default()
    }
    fn save_number(&mut self) -> u32 {
        self.0.value("SAVENUMBER").unwrap_or(0)
    }
    fn gameplay_hint(&mut self) -> u8 {
        self.0.value("GAMEPLAYHINT").unwrap_or(0) as u8
    }
    fn story_hint(&mut self, i: u32) -> u8 {
        self.0.value(&format!("STORYHINT{i}")).unwrap_or(0) as u8
    }
    fn live_content(&mut self, slot: i32) -> Vec<u8> {
        text_of(self.0, &format!("LIVE{slot}")).unwrap_or_default()
    }
    fn portraits(&mut self) -> Vec<Option<Vec<u8>>> {
        let mut slots: Vec<Option<Vec<u8>>> = Vec::new();
        for (label, f) in &self.0.fields {
            let (Some(n), F::Data(_, d)) = (label.strip_prefix("PORTRAIT"), f) else { continue };
            let Ok(slot) = n.parse::<usize>() else { continue };
            if slot >= 16 {
                continue;
            }
            if slots.len() <= slot {
                slots.resize(slot + 1, None);
            }
            let len = d.first().copied().unwrap_or(0) as usize;
            slots[slot] = Some(d.get(1..1 + len).unwrap_or_default().to_vec());
        }
        slots
    }
}

/// savenfo.res as writes it over a manual save's values (`SavedGame::set_nfo`).
pub fn save_info_out(nfo: &Nfo, old: &Out) -> Out {
    let mut v = NfoValues { nfo, old };
    let module = String::from_utf8_lossy(&v.module()).into_owned();
    out_of(&lift::save_info(&mut v, &module), old.id)
}

/// SetEstimatedSaveSize over the loaded save's GAMEINPROGRESS (the archive's entries, as the game
/// extracted them before the module loaded): their sizes, 2,500,000 more unless the module came
/// from a saved state, * 10 / 9 (32-bit); none: 3,750,000.
pub fn estimated_save_size(saved: &SavedGame) -> u32 {
    if saved.in_progress.is_empty() {
        return tsl_module::load::EMPTY_ESTIMATE;
    }
    let mut total = saved.in_progress.iter().fold(0u32, |t, e| t.wrapping_add(e.2.len() as u32));
    let from_state = saved.module.as_ref().is_some_and(|m| saved.in_progress.iter().any(|e| e.1 == restype::SAV && e.0.eq_ignore_ascii_case(&m.name)));
    if !from_state {
        total = total.wrapping_add(tsl_module::load::UNOPENED_SIZE);
    }
    total.wrapping_mul(10) / 9
}

/// The free bytes available to the caller on the volume holding `dir` (GetDiskFreeSpaceExW's
/// first count, which CExoResMan::GetFreeDiskSpace takes), when the system tells.
#[cfg(windows)]
pub fn free_disk_bytes(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, free_to_caller: *mut u64, total: *mut u64, total_free: *mut u64) -> i32;
    }
    let mut probe = dir;
    while !probe.exists() {
        probe = probe.parent()?;
    }
    let wide: Vec<u16> = probe.as_os_str().encode_wide().chain(Some(0)).collect();
    let (mut caller, mut total, mut free) = (0u64, 0u64, 0u64);
    // SAFETY: the pointers are to locals and the string is NUL-terminated.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut caller, &mut total, &mut free) };
    (ok != 0).then_some(caller)
}

#[cfg(not(windows))]
pub fn free_disk_bytes(_dir: &Path) -> Option<u64> {
    None
}

/// A save written through the standalone orchestration: the folder it went into and what the steps
/// did, in their order.
#[derive(Clone, Debug, Default)]
pub struct Saved {
    pub folder: PathBuf,
    /// Each file written (its name in the folder) and size, in the order written.
    pub files: Vec<(String, usize)>,
    /// SAVEGAME.sav's entries, in their order.
    pub entries: Vec<(String, u16)>,
    /// The steps, as tsl-module's names them (the client's calls left out).
    pub steps: Vec<String>,
    /// SaveLoad_Status SaveGame sent (the disk short), if it did.
    pub status: Option<(u8, u32)>,
}

/// The host: tsl-module's SaveGame and the steps over a `SavedGame` and the folders.
pub struct FolderSave<'a> {
    pub env: &'a GameEnv,
    pub saved: &'a mut SavedGame,
    /// The folder "SAVES:" stands for (SaveGame's), when there is one.
    pub saves: Option<PathBuf>,
    /// The archives' date.
    pub build: (u32, u32),
    /// Every module state through tsl-world's savers (the game copies the ones it isn't in).
    pub all_modules: bool,
    /// Write the loaded savenfo.res as it is (a copy, `tsl save write`), not.
    pub copy_info: bool,
    /// The load state SaveGame leaves: the folder and the archive's path.
    state: Option<(String, String)>,
    entries: Option<Vec<Entry>>,
    out: Saved,
    /// Why SaveGame answered 0, or a file that couldn't be written.
    errors: Vec<String>,
}

impl<'a> FolderSave<'a> {
    pub fn new(env: &'a GameEnv, saved: &'a mut SavedGame, build: (u32, u32)) -> FolderSave<'a> {
        FolderSave { env, saved, saves: None, build, all_modules: false, copy_info: false, state: None, entries: None, out: Saved::default(), errors: Vec::new() }
    }

    /// The load state as SaveGame leaves it, for a folder given as it is (`GameEnv::write`).
    pub fn set_folder(&mut self, folder: &Path) {
        let f = folder.to_string_lossy().into_owned();
        self.state = Some((f.clone(), lift_game::savegame_path(&f)));
    }

    /// A name of the game's (an alias and a name, or a path as it is) as a path; "SAVES:" is
    /// `saves`.
    fn resolve(&self, name: &str) -> Option<PathBuf> {
        let rest = match name.get(..lift_game::SAVES.len()) {
            Some(head) if head.eq_ignore_ascii_case(lift_game::SAVES) => &name[lift_game::SAVES.len()..],
            _ => return Some(PathBuf::from(name)),
        };
        let mut p = self.saves.clone()?;
        for part in rest.split('\\').filter(|s| !s.is_empty()) {
            // A name never leaves the saves folder (reject any "..", '/', or drive prefix on all OSes).
            if part == ".." || part.contains("..") || part.contains(['/', ':']) {
                return None;
            }
            p.push(part);
        }
        Some(p)
    }

    /// A folder of the game's resolved, refused when it is one a write must never go to.
    fn folder(&mut self, name: &str) -> Option<PathBuf> {
        let p = self.resolve(name)?;
        if let Some(why) = forbidden(&p) {
            self.errors.push(format!("{}: won't write into {why}", p.display()));
            return None;
        }
        Some(p)
    }

    /// A file of the save written now.
    fn write_file(&mut self, path: &Path, bytes: &[u8]) {
        if let Some(why) = path.parent().and_then(forbidden) {
            self.errors.push(format!("{}: won't write into {why}", path.display()));
            return;
        }
        match std::fs::write(path, bytes) {
            Ok(()) => self.out.files.push((path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), bytes.len())),
            Err(e) => self.errors.push(format!("{}: {e}", path.display())),
        }
    }

    fn step(&mut self, what: impl Into<String>) {
        self.out.steps.push(what.into());
    }

    /// The save's folder (the load state's), resolved.
    fn save_folder(&self) -> Option<PathBuf> {
        self.state.as_ref().and_then(|(f, _)| self.resolve(f))
    }

    /// The loaded folder's other files after the steps, then what was done.
    pub fn finish(mut self) -> Result<Saved, String> {
        if let Some(folder) = self.save_folder() {
            for (name, bytes) in self.saved.extra.clone() {
                self.write_file(&folder.join(&name), &bytes);
            }
            self.out.folder = folder;
        }
        if !self.errors.is_empty() {
            return Err(self.errors.join("; "));
        }
        Ok(self.out)
    }

    /// Why SaveGame answered 0.
    pub fn refusal(&self) -> String {
        match (&self.out.status, self.errors.first()) {
            (_, Some(e)) => e.clone(),
            (Some((kind, code)), None) => format!("not enough disk space to save (SaveLoad_Status {kind}, {code})"),
            (None, None) => "the save's folder could be neither made nor cleaned".into(),
        }
    }

    fn entries(&mut self) -> &mut Vec<Entry> {
        self.entries.get_or_insert_with(|| self.saved.in_progress.clone())
    }
}

impl SaveGame for FolderSave<'_> {
    fn reset_drive_acceleration(&mut self) {}
    fn sound_mode(&mut self, _mode: u32) {}
    fn create_directory(&mut self, alias: &str) -> bool {
        let Some(p) = self.folder(alias) else { return false };
        if let Some(parent) = p.parent()
            && !parent.exists()
            && std::fs::create_dir_all(parent).is_err()
        {
            return false;
        }
        std::fs::create_dir(&p).is_ok()
    }
    fn free_disk_space(&mut self, alias: &str) -> Option<u64> {
        free_disk_bytes(&self.resolve(alias)?)
    }
    fn estimated_save_size(&mut self) -> u32 {
        estimated_save_size(self.saved)
    }
    fn directory_size(&mut self, folder: &str) -> u32 {
        let Some(p) = self.resolve(folder) else { return 0 };
        std::fs::read_dir(p).map_or(0, |d| d.flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).fold(0u32, |t, m| t.wrapping_add(m.len() as u32)))
    }
    fn send_save_load_status(&mut self, _player: u32, kind: u8, code: u32) {
        self.out.status = Some((kind, code));
    }
    /// CleanDirectory(folder, 0, 0): the folder's files of a known resource type removed.
    fn clean_directory(&mut self, folder: &str) -> bool {
        let Some(p) = self.folder(folder) else { return false };
        let Ok(dir) = std::fs::read_dir(&p) else { return false };
        let mut ok = true;
        for e in dir.flatten() {
            let path = e.path();
            if !path.is_file() {
                continue;
            }
            let known = path.extension().and_then(|x| x.to_str()).and_then(tsl_formats::ResType::from_extension).is_some();
            if known && std::fs::remove_file(&path).is_err() {
                ok = false;
            }
        }
        self.step(format!("CleanDirectory({folder})"));
        ok
    }
    fn set_save_state(&mut self, folder: &str, archive: &str) {
        self.state = Some((folder.to_string(), archive.to_string()));
    }
    fn start_load(&mut self, _kind: u32) {}
    fn alias_path(&mut self, alias: &str) -> String {
        match (&self.saves, alias.eq_ignore_ascii_case(lift_game::SAVES_ALIAS)) {
            (Some(p), true) => {
                let mut s = p.to_string_lossy().into_owned();
                if !s.ends_with('\\') && !s.ends_with('/') {
                    s.push('\\');
                }
                s
            }
            _ => String::new(),
        }
    }
    fn camera_for_screenshot(&mut self) {}
    /// DoSaveGameScreenShot(path): the picture the viewer took (else the loaded one) as path.tga.
    fn screenshot(&mut self, path: &str) {
        self.step(format!("DoSaveGameScreenShot({path})"));
        if let Some(bytes) = self.saved.screen.clone() {
            let p = PathBuf::from(format!("{path}.tga"));
            self.write_file(&p, &bytes);
        }
    }
    fn draw_frame(&mut self) {}
    fn clear_autosave_flags(&mut self) {}
}

impl InfoValues for FolderSave<'_> {
    fn area_name(&mut self) -> Vec<u8> {
        InfoOf(&self.saved.info).area_name()
    }
    fn played_seconds(&mut self) -> u32 {
        InfoOf(&self.saved.info).played_seconds()
    }
    fn cheat_flags(&mut self) -> u8 {
        InfoOf(&self.saved.info).cheat_flags()
    }
    fn save_name(&mut self) -> Vec<u8> {
        InfoOf(&self.saved.info).save_name()
    }
    fn timestamp(&mut self) -> u64 {
        InfoOf(&self.saved.info).timestamp()
    }
    fn pc_name(&mut self) -> Vec<u8> {
        InfoOf(&self.saved.info).pc_name()
    }
    fn save_number(&mut self) -> u32 {
        InfoOf(&self.saved.info).save_number()
    }
    fn gameplay_hint(&mut self) -> u8 {
        InfoOf(&self.saved.info).gameplay_hint()
    }
    fn story_hint(&mut self, i: u32) -> u8 {
        InfoOf(&self.saved.info).story_hint(i)
    }
    fn live_content(&mut self, slot: i32) -> Vec<u8> {
        InfoOf(&self.saved.info).live_content(slot)
    }
    fn portraits(&mut self) -> Vec<Option<Vec<u8>>> {
        InfoOf(&self.saved.info).portraits()
    }
}

impl SaveSteps for FolderSave<'_> {
    /// LASTMODULE as the save holds it (the loaded file's, or what the simulation set).
    fn module_resource_name(&mut self) -> String {
        text_of(&self.saved.info, "LASTMODULE").map(|t| String::from_utf8_lossy(&t).into_owned()).or_else(|| self.saved.module.as_ref().map(|m| m.name.clone())).unwrap_or_default()
    }
    fn save_state(&mut self) -> (String, String) {
        self.state.clone().unwrap_or_default()
    }
    /// (tsl-module's lift over the module's state) and the states a simulation left.
    fn save_module_state(&mut self) {
        let include = |m: &str| self.env.include(m);
        let every = self.all_modules.then_some((&self.env.res as &dyn Resources, &self.env.talk as &dyn Talk));
        let mut files = self.entries.take().unwrap_or_else(|| self.saved.in_progress.clone());
        self.saved.put_module_states(&mut files, &self.env.rules, self.build, &include, every);
        self.entries = Some(files);
        self.step("save_module_state");
    }
    /// : the members' files and the inventory (UpdateMembers, UpdateInventory), then
    /// SaveTableInfo's PARTYTABLE.res.
    fn save_party(&mut self, folder: &str, update: bool) {
        if update {
            let mut files = self.entries.take().unwrap_or_else(|| self.saved.in_progress.clone());
            self.saved.put_party(&mut files, &self.env.rules);
            self.entries = Some(files);
        }
        self.step(format!("save_party({folder}, {})", u8::from(update)));
        if let (Some(p), Some(table)) = (self.resolve(folder), self.saved.party.as_ref()) {
            let bytes = super::party::write_party_table(table);
            self.write_file(&p.join(PARTY_FILE), &bytes);
        }
    }
    fn save_globals(&mut self, folder: &str) {
        self.step(format!("CSWGlobalVariableTable::Save({folder})"));
        if let (Some(p), Some(g)) = (self.resolve(folder), self.saved.globals.as_ref()) {
            let bytes = super::globals::write_table(g);
            self.write_file(&p.join(GLOBALS_FILE), &bytes);
        }
    }
    /// The steps' fields, or for a copy the loaded file as it is.
    fn write_info(&mut self, path: &str, _restype: u16, fields: &[Field]) {
        self.step(format!("WriteGFFFile({path})"));
        let Some(p) = self.resolve(path) else { return };
        let out = if self.copy_info { self.saved.info.clone() } else { out_of(fields, self.saved.info.id) };
        let bytes = write_gff(b"NFO ", &out);
        let p = p.with_file_name(INFO_FILE);
        self.write_file(&p, &bytes);
    }
    fn create_archive(&mut self, path: &str) {
        self.step(format!("CERFFile::Create({path})"));
    }
    /// ImportFiles: GAMEINPROGRESS's files in FindFirstFile's order.
    fn import_files(&mut self, folder: &str, _bar: (i32, i32)) {
        self.step(format!("CERFFile::ImportFiles({folder})"));
        import_order(self.entries());
    }
    fn finish_archive(&mut self, path: &str, _read_back: bool) {
        self.step(format!("CERFFile::Finish({path})"));
        let entries = self.entries().clone();
        self.out.entries = entries.iter().map(|e| (e.0.clone(), e.1)).collect();
        let bytes = super::erf::write_erf(b"MOD ", &entries, self.build);
        if let Some(p) = self.resolve(path) {
            let p = p.with_file_name(GAME_FILE);
            self.write_file(&p, &bytes);
        }
    }
}

/// The screenshot's file name SaveGame's path ends in.
pub const SCREENSHOT_NAME: &str = SCREEN_FILE;

impl GameEnv {
    /// CServerExoAppInternal::SaveGame(number, name) and over `saved`, `saves` the
    /// folder "SAVES:" stands for: the slot "%06d - %s" made (or its files of a known type
    /// removed), the disk checked against the estimate, the screenshot (`saved.screen`), then the
    /// steps. Refuses the game's cloudsaves folder and the protected save slots.
    pub fn save_game(&self, saved: &mut SavedGame, saves: &Path, number: i32, name: &str, options: &super::env::WriteOptions) -> Result<Saved, String> {
        if let Some(why) = forbidden(saves) {
            return Err(format!("{}: won't write into {why}", saves.display()));
        }
        std::fs::create_dir_all(saves).map_err(|e| format!("{}: {e}", saves.display()))?;
        let build = self.prepare(saved, options);
        let mut h = FolderSave::new(self, saved, build);
        h.saves = Some(saves.to_path_buf());
        h.all_modules = options.all_modules;
        h.copy_info = options.nfo.is_none();
        if lift_game::save_game(&mut h, number, name, 0) == 0 {
            return Err(h.refusal());
        }
        lift::save_steps(&mut h);
        h.finish()
    }

    /// alone into the folder `out` (made if need be).
    pub(super) fn save_steps_into(&self, saved: &mut SavedGame, out: &Path, build: (u32, u32), options: &super::env::WriteOptions) -> Result<Saved, String> {
        std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
        let mut h = FolderSave::new(self, saved, build);
        h.all_modules = options.all_modules;
        h.copy_info = options.nfo.is_none();
        h.set_folder(out);
        if let Some(bytes) = h.saved.screen.clone() {
            h.write_file(&out.join(SCREEN_FILE), &bytes);
        }
        lift::save_steps(&mut h);
        h.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fields_become_the_writers_out() {
        let fields = vec![
            Field::new("B", Value::Byte(7)),
            Field::new("W", Value::Word(0x1234)),
            Field::new("I", Value::Int(-2)),
            Field::new("Q", Value::Dword64(1 << 40)),
            Field::new("S", Value::String(b"text".to_vec())),
            Field::new("R", Value::ResRef(b"PO_PMIRA".to_vec())),
            Field::new("T", Value::Struct(0, vec![Field::new("D", Value::Dword(9))])),
        ];
        let o = out_of(&fields, u32::MAX);
        assert_eq!(o.value("B"), Some(7));
        assert_eq!(o.value("I"), Some(0xffff_fffe));
        assert_eq!(text_of(&o, "S"), Some(b"text".to_vec()));
        assert_eq!(o.get("R"), Some(&F::Data(crate::gff::RESREF,b"\x08po_pmira".to_vec())), "WriteFieldCResRef lowercases");
        assert!(matches!(o.get("T"), Some(F::Struct(s)) if s.id == 0 && s.value("D") == Some(9)));
        // Read back as the steps read a built file: the same fields.
        let nfo = Nfo { area_name: b"Peragus".to_vec(), played: 5, cheat: 2, name: b"n".to_vec(), timestamp: 7, number: 3, portraits: vec!["po_a".into(), "po_b".into()], ..Nfo::default() };
        let old = Out::new(u32::MAX);
        let built = save_info_out(&nfo, &old);
        let again = lift::save_info(&mut InfoOf(&built), "");
        assert_eq!(out_of(&again, u32::MAX), built);

        // Updated LASTMODULE and PCNAME override stale values from old savenfo.res; empty falls back to old.
        let mut stale = Out::new(u32::MAX);
        stale.string("LASTMODULE", b"101per");
        stale.string("PCNAME", b"OldName");
        let updated = Nfo { last_module: b"201tel".to_vec(), pc_name: b"Exile".to_vec(), ..nfo.clone() };
        let out_updated = save_info_out(&updated, &stale);
        assert_eq!(text_of(&out_updated, "LASTMODULE"), Some(b"201tel".to_vec()));
        assert_eq!(text_of(&out_updated, "PCNAME"), Some(b"Exile".to_vec()));
        let out_fallback = save_info_out(&nfo, &stale);
        assert_eq!(text_of(&out_fallback, "LASTMODULE"), Some(b"101per".to_vec()));
        assert_eq!(text_of(&out_fallback, "PCNAME"), Some(b"OldName".to_vec()));
    }

    #[test]
    fn saves_resolves_and_refuses_path_traversal_and_cloudsaves() {
        let root = std::env::temp_dir().join(format!("tsl-world-orchestration-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let env = GameEnv::open_empty();
        let mut saved = SavedGame::new_game(None, Out::new(u32::MAX), (126, 0));
        let mut h = FolderSave::new(&env, &mut saved, (126, 0));
        h.saves = Some(root.clone());
        assert_eq!(h.resolve(r"SAVES:000004 - Game3\SAVEGAME"), Some(root.join("000004 - Game3").join("SAVEGAME")));
        assert_eq!(h.resolve(r"SAVES:000004 - ..\..\elsewhere"), None, "no way out of the saves folder");
        assert_eq!(h.resolve("SAVES:000004 - a/../../b"), None);
        assert!(!h.create_directory(r"SAVES:000005 - ..\x") && !h.clean_directory(r"SAVES:000005 - ..\x"));
        assert!(h.create_directory("SAVES:000004 - Game3"));
        assert!(!h.create_directory("SAVES:000004 - Game3"), "there already");
        assert!(!h.create_directory(r"SAVES:cloudsaves\000002 - Game1"), "cloudsaves forbidden");
        assert!(!h.clean_directory(r"SAVES:cloudsaves\000002 - Game1"));
        assert!(SaveGame::alias_path(&mut h, "SAVES").ends_with('\\'));
        drop(h);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn free_disk_bytes_resolves_through_missing_descendant() {
        let missing = std::env::temp_dir().join(format!("redemption-nonexistent-saves-{}", std::process::id())).join("saves");
        let _ = std::fs::remove_dir_all(missing.parent().unwrap());
        #[cfg(windows)]
        assert!(free_disk_bytes(&missing).is_some_and(|b| b > 0));
    }
}
