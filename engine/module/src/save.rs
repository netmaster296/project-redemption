//! The module's side of a save: the current module's state into GAMEINPROGRESS:<module>.sav, as
//! CServerExoAppInternal::SaveGame's steps and StartNewModule's transition save
//! write it.

/// The archive's folder.
pub const FOLDER: &str = "GAMEINPROGRESS:";
/// The resource types the archive gets, in the order it gets them.
pub const GIT: u16 = 2023;
pub const ARE: u16 = 2012;
pub const IFO: u16 = 2014;

/// The module's fields the save sets.
pub mod at {
    pub const ARCHIVE: usize = 0x208;
    pub const IFO_STRUCT: usize = 0x20c;
    pub const IFO_GFF: usize = 0x210;
    pub const PARTY_IDS: usize = 0x214;
    pub const ENTRY_COUNT: usize = 0x22c;
    pub const IS_NWM: usize = 0x220;
}

/// The game the save's steps run over.
pub trait ModuleSave {
    /// GetModule: the module's resource name, None without a module.
    fn module(&mut self) -> Option<String>;
    /// CServerExoAppInternal::IncludeModuleInSave(name).
    fn include(&mut self, name: &str) -> bool;
    /// = 1.
    fn set_saved_state(&mut self);
    /// ResolveFileName(file, 0xbc1) and DeleteFileA.
    fn delete_old(&mut self, file: &str);
    /// The new CERFFile and id list; Create(file), SetVersion("MOD V1.0")
    /// WriteHeader, WriteStringTable, = entries and SetNumEntries(entries).
    fn create_archive(&mut self, file: &str, entries: u32);
    fn create_ifo(&mut self) -> bool;
    /// CreateGFFFile failed: the archive deleted, the CResGFF's deleting destructor, the struct
    /// freed, the three fields 0.
    fn drop_archive(&mut self);
    fn save_ifo_start(&mut self);
    /// : GAMEINPROGRESS:REPUTE.
    fn save_factions(&mut self);
    /// != 0.
    fn has_archive(&mut self) -> bool;
    fn save_git(&mut self);
    /// The load bar's counter = step and its stall event.
    fn load_bar(&mut self, step: u32);
    fn is_nwm(&mut self) -> bool;
    fn save_are(&mut self);
    fn save_ifo(&mut self, folder: &str);
    fn finish_archive(&mut self);
}

/// : the name after its last ':'.
pub fn module_name(resource_name: &str) -> &str {
    resource_name.rsplit(':').next().unwrap_or(resource_name)
}

/// archive name: the folder and the resource name after its first ':' (or all
/// of it without one).
pub fn archive_name(resource_name: &str) -> String {
    let rest = match resource_name.find(':') {
        Some(colon) => &resource_name[colon + 1..],
        None => resource_name,
    };
    format!("{FOLDER}{rest}")
}

/// IncludeModuleInSave over modulesave.2da's includeinsave on the module's row (None: no row,
/// no table or no number there).
pub fn include_module_in_save(includeinsave: Option<i32>) -> bool {
    includeinsave.is_none_or(|v| v != 0)
}

pub fn save_module_state(h: &mut impl ModuleSave) -> u32 {
    let Some(resource_name) = h.module() else { return 1 };
    if !h.include(module_name(&resource_name)) {
        return 1;
    }
    let file = archive_name(&resource_name);
    open_archive(h, FOLDER, &file);
    if save_module_in_progress(h) == 0 {
        return 0;
    }
    close_archive(h, FOLDER, &file)
}

pub fn open_archive(h: &mut impl ModuleSave, _folder: &str, file: &str) {
    h.set_saved_state();
    if !h.create_ifo() {
        h.drop_archive();
        return;
    }
    h.delete_old(file);
    h.create_archive(file, 3);
    h.save_ifo_start();
    h.save_factions();
}

/// CSWSModule::SaveModuleInProgress.
pub fn save_module_in_progress(h: &mut impl ModuleSave) -> u32 {
    if !h.has_archive() {
        return 0;
    }
    h.save_git();
    h.load_bar(1);
    1
}

pub fn close_archive(h: &mut impl ModuleSave, folder: &str, _file: &str) -> u32 {
    if !h.has_archive() {
        return 0;
    }
    if !h.is_nwm() {
        h.save_are();
    }
    h.save_ifo(folder);
    h.finish_archive();
    1
}

/// A host that records the steps and answers from given state: the runtime shadow's prediction
/// and the tests'.
#[derive(Clone, Debug, Default)]
pub struct Script {
    pub module: Option<String>,
    pub include: bool,
    pub ifo_created: bool,
    pub nwm: bool,
    /// The archive exists (set by `create_archive`, cleared by its end).
    pub archive: bool,
    pub steps: Vec<String>,
    /// The resources the archive gets, in order (name, type): what the shadow compares with the
    /// ERF writes it observes.
    pub written: Vec<(String, u16)>,
    /// The area's resref, for the GIT's and ARE's names.
    pub area: String,
}

impl ModuleSave for Script {
    fn module(&mut self) -> Option<String> {
        self.module.clone()
    }
    fn include(&mut self, name: &str) -> bool {
        self.steps.push(format!("include {name}"));
        self.include
    }
    fn set_saved_state(&mut self) {
        self.steps.push("saved state".into());
    }
    fn delete_old(&mut self, file: &str) {
        self.steps.push(format!("delete {file}"));
    }
    fn create_archive(&mut self, file: &str, entries: u32) {
        self.archive = true;
        self.steps.push(format!("archive {file} {entries}"));
    }
    fn create_ifo(&mut self) -> bool {
        self.ifo_created
    }
    fn drop_archive(&mut self) {
        self.archive = false;
        self.steps.push("archive dropped".into());
    }
    fn save_ifo_start(&mut self) {
        self.steps.push("ifo start".into());
    }
    fn save_factions(&mut self) {
        self.steps.push("factions".into());
    }
    fn has_archive(&mut self) -> bool {
        self.archive
    }
    fn save_git(&mut self) {
        self.written.push((self.area.clone(), GIT));
        self.steps.push("git".into());
    }
    fn load_bar(&mut self, step: u32) {
        self.steps.push(format!("load bar {step}"));
    }
    fn is_nwm(&mut self) -> bool {
        self.nwm
    }
    fn save_are(&mut self) {
        self.written.push((self.area.clone(), ARE));
        self.steps.push("are".into());
    }
    fn save_ifo(&mut self, folder: &str) {
        self.written.push(("module".into(), IFO));
        self.steps.push(format!("ifo {folder}"));
    }
    fn finish_archive(&mut self) {
        self.archive = false;
        self.steps.push("finish".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(module_name("CURRENTGAME:001ebo"), "001ebo");
        assert_eq!(module_name("a:b:c"), "c");
        assert_eq!(module_name("plain"), "plain");
        assert_eq!(archive_name("CURRENTGAME:001ebo"), "GAMEINPROGRESS:001ebo");
        assert_eq!(archive_name("a:b:c"), "GAMEINPROGRESS:b:c");
        assert_eq!(archive_name("plain"), "GAMEINPROGRESS:plain");
        assert!(include_module_in_save(None) && include_module_in_save(Some(1)) && !include_module_in_save(Some(0)));
    }

    #[test]
    fn the_state_goes_into_its_archive_in_the_games_order() {
        let mut s = Script { module: Some("CURRENTGAME:201tel".into()), include: true, ifo_created: true, area: "201tel".into(), ..Script::default() };
        assert_eq!(save_module_state(&mut s), 1);
        assert_eq!(
            s.steps,
            ["include 201tel", "saved state", "delete GAMEINPROGRESS:201tel", "archive GAMEINPROGRESS:201tel 3", "ifo start", "factions", "git", "load bar 1", "are", "ifo GAMEINPROGRESS:", "finish"]
        );
        assert_eq!(s.written, [("201tel".to_string(), GIT), ("201tel".to_string(), ARE), ("module".to_string(), IFO)]);
        // Left out by modulesave.2da: nothing.
        let mut s = Script { module: Some("CURRENTGAME:001ebo".into()), ..Script::default() };
        save_module_state(&mut s);
        assert_eq!(s.steps, ["include 001ebo"]);
        // CreateGFFFile failing: returns 0 without deleting old save, and writes nothing.
        let mut s = Script { module: Some("CURRENTGAME:x".into()), include: true, ..Script::default() };
        assert_eq!(save_module_state(&mut s), 0);
        assert!(s.written.is_empty() && s.steps.ends_with(&["archive dropped".to_string()]), "{:?}", s.steps);
        assert!(!s.steps.iter().any(|st| st.starts_with("delete ")), "{:?}", s.steps);
    }
}
