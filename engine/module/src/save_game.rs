//! The server application's save and load entry points and the decisions a module change makes
//! about saving, as CServerExoAppInternal runs them.
//! The steps a save then runs over the next frame are `save_steps`.
//!
//! - `enough_disk_space`:, MainLoop's test before its
//! autosave: GetFreeDiskSpace("SAVES:") into a 64-bit count that starts at 0 (its answer
//! unread), divided by 0x4000 (`__aulldiv`), above 0x640 (a signed 64-bit compare): more than
//! 1600 units of 16 KiB.

use std::fmt;

use crate::load::{self, Load, NO_TYPE, add_game_in_progress, remove_game_in_progress};
use crate::resources::{MOD, NWM, RIM, RSV, SAV};


pub const SAVES: &str = "SAVES:";
pub const SAVES_ALIAS: &str = "SAVES";
pub const SAVEGAME: &str = "SAVEGAME";
pub const SEPARATOR: &str = "\\";
/// MainLoop's autosave: SaveGame(1, "AUTOSAVE", 0, 1); DoPCAutosave's folder too.
pub const AUTOSAVE: &str = "AUTOSAVE";
pub const AUTOSAVE_NUMBER: i32 = 1;
/// The quicksave's number: SaveGame draws no frame for it.
pub const QUICKSAVE_NUMBER: i32 = 0;
pub const SOUND_SAVING: u32 = 3;
pub const SOUND_POP: u32 = 0;
/// The load state's kind for a save.
pub const KIND_SAVE: u32 = 2;
/// SendServerToPlayerSaveLoad_Status's kind and code when the disk is short.
pub const STATUS_KIND: u8 = 2;
pub const STATUS_SHORT: u32 = 1;
/// The module camera's id SaveGame asks the client module's area for.
pub const SCREENSHOT_CAMERA: u32 = 0x106a;
/// The GUI manager's and UpdateScreen's frame time.
pub const FRAME_SECONDS: f32 = 0.033_333_335;
/// : the free bytes in units of 0x4000, more than 0x640 of them.
pub const SPACE_UNIT: u64 = 0x4000;
pub const SPACE_UNITS: i64 = 0x640;
pub const LOAD_BAR: i32 = 10;
pub const LOAD_STEPS: [(u32, u32); 5] = [(0, 10), (1, 20), (2, 23), (3, 23), (4, 23)];
/// modulesave.2da and the columns the module change reads.
pub const MODULESAVE: &str = "modulesave";
pub const AUTOSAVE_ON_ENTER: &str = "AutoSaveOnEnter";
pub const DELETE_SAVE_GROUP: &str = "DeleteSaveGroupOnEnter";
pub const SAVE_GROUP: &str = "SaveGroup";
pub const MODULE_NAME: &str = "ModuleName";
pub const FORCE: &str = "force";
pub const NO: &str = "no";
pub const YES: &str = "yes";
/// The game in progress's folder.
pub const GAME_IN_PROGRESS: &str = "GAMEINPROGRESS:";
/// The area's OnExit script index.
pub const ON_EXIT: u32 = 3;

/// "%06d - %s": a save folder's name.
pub fn folder_name(number: i32, name: &str) -> String {
    format!("{number:06} - {name}")
}

/// "SAVES:%06d - %s".
pub fn saves_folder(number: i32, name: &str) -> String {
    format!("{SAVES}{}", folder_name(number, name))
}

/// The archive's path: the folder, "\" and "SAVEGAME".
pub fn savegame_path(folder: &str) -> String {
    format!("{folder}{SEPARATOR}{SAVEGAME}")
}

/// The screenshot's path, "%s%06d - %s%sScreen" of the SAVES alias's path, the
/// number, the name and "\".
pub fn screenshot_path(alias_path: &str, number: i32, name: &str) -> String {
    format!("{alias_path}{number:06} - {name}{SEPARATOR}Screen")
}

/// folder: "SAVES:" and "%06d - %s", or the name as given for number -1.
pub fn load_folder(number: i32, name: &str) -> String {
    if number == -1 { format!("{SAVES}{name}") } else { saves_folder(number, name) }
}

/// over GetFreeDiskSpace's count (0 when it doesn't write one).
pub fn enough_disk_space(free: u64) -> bool {
    ((free / SPACE_UNIT) as i64) > SPACE_UNITS
}

/// Strict `%i` integer scan: returns `None` when the cell contains no digits (preventing
/// non-numeric 2DA cells like `"****"` or `"none"` from silently parsing as `Some(0)`).
pub fn scan_i_strict(text: &str) -> Option<i32> {
    let t = text.trim_start();
    let (neg, t) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let b = t.as_bytes();
    let (radix, digits) = if b.len() >= 2 && b[0] == b'0' && (b[1] == b'x' || b[1] == b'X') && b.get(2).is_some_and(u8::is_ascii_hexdigit) {
        (16, &t[2..])
    } else if b.first() == Some(&b'0') {
        (8, t)
    } else {
        (10, t)
    };
    let mut v: u32 = 0;
    let mut any = false;
    for c in digits.chars() {
        let Some(d) = c.to_digit(radix) else { break };
        any = true;
        v = v.wrapping_mul(radix).wrapping_add(d);
    }
    if !any {
        return None;
    }
    Some(if neg { (v as i32).wrapping_neg() } else { v as i32 })
}

/// C's `sscanf(text, "%i", &v)` into a 0 (GetINTEntry's binary branch): an optional sign, then
/// "0x" hex, a leading 0's octal or decimal digits; nothing read leaves the 0.
pub fn scan_i(text: &str) -> i32 {
    scan_i_strict(text).unwrap_or(0)
}

// --- a 2DA as C2DA answers --------------------------------------------------------------------------

/// A row of a 2DA: by label (GetRowIndex: case-insensitive, the first match) or index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row<'a> {
    Label(&'a str),
    Index(i32),
}

/// A 2DA as C2DA's getters answer (the binary form the game ships).
pub trait Table {
    /// : the rows.
    fn row_count(&self) -> i32;
    /// The cell's text: None outside the table (C2DA's row or column -1), "" for an empty cell.
    fn cell(&self, row: Row, column: &str) -> Option<String>;
    /// C2DA::GetINTEntry: `sscanf("%i")` of the cell; None for empty or non-numeric cells.
    fn int_entry(&self, row: Row, column: &str) -> Option<i32> {
        self.cell(row, column).filter(|t| !t.is_empty()).and_then(|t| scan_i_strict(&t))
    }
    /// C2DA::GetCExoStringEntry: the cell's text, when it has any.
    fn string_entry(&self, row: Row, column: &str) -> Option<String> {
        self.cell(row, column).filter(|t| !t.is_empty())
    }
}

impl Table for tsl_formats::twoda::TwoDA {
    fn row_count(&self) -> i32 {
        self.rows() as i32
    }
    fn cell(&self, row: Row, column: &str) -> Option<String> {
        let r = match row {
            Row::Label(l) => self.row_labels.iter().position(|x| x.eq_ignore_ascii_case(l))?,
            Row::Index(i) => usize::try_from(i).ok().filter(|&i| i < self.rows())?,
        };
        let c = self.column(column)?;
        Some(self.cell(r, c).to_string())
    }
}

// --- SaveGame -------------------------------------------------------------------------------------------

/// What SaveGame asks of the client, the server, the resource manager and the file system.
pub trait SaveGame {
    /// The client internal's camera-relative control, when it has one: its dispatch table
    /// (CClientExoAppInternal::ResetDriveAcceleration's body).
    fn reset_drive_acceleration(&mut self);
    /// on the sound mixer's holder: `mode` pushed (0 pops).
    fn sound_mode(&mut self, mode: u32);
    /// CExoResMan::CreateDirectory2(alias): false when it fails (the folder is there) or the
    /// alias resolves to nothing.
    fn create_directory(&mut self, alias: &str) -> bool;
    /// CExoResMan::GetFreeDiskSpace(alias, &free): None unless it answers 1.
    fn free_disk_space(&mut self, alias: &str) -> Option<u64>;
    /// : the estimated save size (SetEstimatedSaveSize's).
    fn estimated_save_size(&mut self) -> u32;
    /// CExoBaseInternal::GetDirectorySize(folder): the folder's files' bytes (a DWORD).
    fn directory_size(&mut self, folder: &str) -> u32;
    /// CSWSMessage::SendServerToPlayerSaveLoad_Status(player, kind, code) (nothing goes to a
    /// player 0).
    fn send_save_load_status(&mut self, player: u32, kind: u8, code: u32);
    /// CExoResMan::CleanDirectory(folder, 0, 0): false when it fails.
    fn clean_directory(&mut self, folder: &str) -> bool;
    fn set_save_state(&mut self, folder: &str, archive: &str);
    /// : the client told the save started.
    fn start_load(&mut self, kind: u32);
    /// CExoAliasList::GetAliasPath(alias, 0): the folder an alias stands for, with its trailing
    /// '\' ("" for an alias the list doesn't have).
    fn alias_path(&mut self, alias: &str) -> String;
    /// The client module's area's camera 0x106a, when there is one
    /// SetCameraForScreenShot.
    fn camera_for_screenshot(&mut self);
    /// CAppManager::DoSaveGameScreenShot(path).
    fn screenshot(&mut self, path: &str);
    /// on the GUI manager and UpdateScreen(1/30, 0, 0): a frame drawn.
    fn draw_frame(&mut self);
    fn clear_autosave_flags(&mut self);
}

/// CServerExoAppInternal::SaveGame(number, name, player).
pub fn save_game(h: &mut (impl SaveGame + ?Sized), number: i32, name: &str, player: u32) -> u32 {
    h.reset_drive_acceleration();
    h.sound_mode(SOUND_SAVING);
    h.create_directory(SAVES);
    let folder = saves_folder(number, name);
    if let Some(free) = h.free_disk_space(SAVES) {
        let needed = u64::from(h.estimated_save_size());
        let room = free.saturating_add(u64::from(h.directory_size(&folder)));
        if needed > room {
            h.send_save_load_status(player, STATUS_KIND, STATUS_SHORT);
            h.sound_mode(SOUND_POP);
            return 0;
        }
    }
    if !h.create_directory(&folder) && !h.clean_directory(&folder) {
        h.sound_mode(SOUND_POP);
        return 0;
    }
    let archive = savegame_path(&folder);
    h.set_save_state(&folder, &archive);
    h.start_load(KIND_SAVE);
    let alias = h.alias_path(SAVES_ALIAS);
    if !alias.is_empty() {
        h.camera_for_screenshot();
        h.screenshot(&screenshot_path(&alias, number, name));
    }
    if number != QUICKSAVE_NUMBER {
        h.draw_frame();
    }
    h.clear_autosave_flags();
    1
}

// --- : a save's folder read back --------------------------------------------------------------

/// What asks of the client and the server.
pub trait LoadGame {
    /// : the load bar.
    fn load_bar(&mut self, value: i32, hint: bool);
    /// : a load step's weight.
    fn load_step(&mut self, step: u32, weight: u32);
    /// CExoResMan::AddResourceDirectory / RemoveResourceDirectory.
    fn add_resource_directory(&mut self, alias: &str);
    fn remove_resource_directory(&mut self, alias: &str);
    /// CSWPartyTable::LoadTableInfo.
    fn load_party_table(&mut self);
    /// : the global variable table's Load("GLOBALVARS").
    fn load_globals(&mut self);
    /// = 1 (the game came from a save).
    fn set_loaded_from_save(&mut self);
    fn clear_autosave_flags(&mut self);
    /// CServerExoAppInternal::LoadModule(module, player).
    fn load_module(&mut self, module: &str, player: u32) -> u32;
}

pub fn load_game(h: &mut (impl LoadGame + ?Sized), number: i32, name: &str, module: &str, player: u32) -> u32 {
    h.load_bar(LOAD_BAR, true);
    for (step, weight) in LOAD_STEPS {
        h.load_step(step, weight);
    }
    let folder = load_folder(number, name);
    h.add_resource_directory(&folder);
    h.load_party_table();
    h.load_globals();
    h.remove_resource_directory(&folder);
    h.set_loaded_from_save();
    h.clear_autosave_flags();
    h.load_module(module, player)
}

// --- the module change's choices --------------------------------------------------------------------------

/// What AutoSaveOnEnteringModule reads besides modulesave.2da.
pub trait AutosaveChoice {
    fn autosave_flag(&mut self) -> u32;
    /// The client options' autosave bit (GetClientOptions +8, bit 2).
    fn autosave_option(&mut self) -> bool;
    fn clear_autosave_flags(&mut self);
}

/// CServerExoAppInternal::AutoSaveOnEnteringModule(module, modulesave): 1 to autosave.
pub fn auto_save_on_entering_module(h: &mut (impl AutosaveChoice + ?Sized), modulesave: &dyn Table, module: &str) -> u32 {
    let Some(value) = modulesave.string_entry(Row::Label(module), AUTOSAVE_ON_ENTER) else {
        h.clear_autosave_flags();
        return 1;
    };
    let answer = if value.eq_ignore_ascii_case(FORCE) {
        1
    } else if value.eq_ignore_ascii_case(NO) {
        0
    } else {
        if h.autosave_flag() == 0 {
            return 0;
        }
        if value.eq_ignore_ascii_case(YES) { u32::from(h.autosave_option()) } else { 1 }
    };
    if answer != 0 {
        h.clear_autosave_flags();
    }
    answer
}

/// The files DoModuleEnterSaveCleanup removes: CExoResMan::RemoveFile(name, 0x809).
pub trait RemoveFile {
    fn remove_file(&mut self, name: &str, restype: u16);
}

/// CServerExoAppInternal::DoModuleEnterSaveCleanup(module, modulesave).
pub fn module_enter_save_cleanup(h: &mut (impl RemoveFile + ?Sized), modulesave: &dyn Table, module: &str) {
    let Some(group) = modulesave.int_entry(Row::Label(module), DELETE_SAVE_GROUP) else { return };
    for row in 0..modulesave.row_count() {
        if modulesave.int_entry(Row::Index(row), SAVE_GROUP) != Some(group) {
            continue;
        }
        if let Some(name) = modulesave.string_entry(Row::Index(row), MODULE_NAME) {
            h.remove_file(&format!("{GAME_IN_PROGRESS}{name}"), SAV);
        }
    }
}

/// The modules DoModuleEnterSaveCleanup takes out of the game in progress, in its order.
pub fn save_group_cleanup(modulesave: &dyn Table, module: &str) -> Vec<String> {
    struct Names(Vec<String>);
    impl RemoveFile for Names {
        fn remove_file(&mut self, name: &str, _: u16) {
            self.0.push(name[GAME_IN_PROGRESS.len()..].to_string());
        }
    }
    let mut n = Names(Vec::new());
    module_enter_save_cleanup(&mut n, modulesave, module);
    n.0
}

/// What asks beyond LoadModule's queries: CExoInput::UnpauseRumble, last.
pub trait ModuleSource: Load {
    fn unpause_rumble(&mut self);
}

/// : 1 when the module would come from the game in progress (or the name is
/// empty), 0 when it would come from elsewhere or isn't found.
pub fn module_in_progress(h: &mut (impl ModuleSource + ?Sized), name: &str) -> u32 {
    if name.is_empty() {
        return 1;
    }
    let mut found = NO_TYPE;
    let mut saved = 0;
    if h.include_module_in_save(name) {
        add_game_in_progress(h);
        for t in [RSV, SAV] {
            if found == NO_TYPE && h.exists(name, t) {
                found = t;
                saved = 1;
            }
        }
        remove_game_in_progress(h);
    }
    if found == NO_TYPE {
        h.add_resource_directory("NWMFILES:");
        if h.exists(name, NWM) {
            found = NWM;
            saved = 0;
        }
        h.remove_resource_directory("NWMFILES:");
    }
    if found == NO_TYPE {
        h.add_resource_directory("MODULES:");
        h.add_modules_folders();
        for t in [MOD, RIM] {
            if found == NO_TYPE && h.exists(name, t) {
                found = t;
                saved = 0;
            }
        }
        h.remove_resource_directory("MODULES:");
        h.remove_modules_folders();
    }
    h.unpause_rumble();
    if found == NO_TYPE { 0 } else { saved }
}

impl ModuleSource for load::Script {
    fn unpause_rumble(&mut self) {}
}

// --- the per-frame map and the module change's area exits ----------------------------------------------------

/// What UpdateMapData reads and calls (positions and orientations as the floats' bits).
pub trait MapData {
    /// CClientExoApp::GetSWParty's party (+0: the slots in use), None without one.
    fn party_count(&mut self) -> Option<i32>;
    /// CServerExoAppInternal::GetModule's module, with its area map when it has one:
    /// None without a module, Some(false) without a map.
    fn module_map(&mut self) -> Option<bool>;
    fn character(&mut self, slot: i32) -> Option<([u32; 3], [u32; 3])>;
    /// CSWSAreaMap::SetWorldPointExplored(x, y, z, radius).
    fn set_world_point_explored(&mut self, position: [u32; 3], radius: u32);
    /// CSWSAreaMap::SetPartyMemberWorldLocation(slot, x, y, z).
    fn set_member_location(&mut self, slot: i32, position: [u32; 3]);
    /// CSWSAreaMap::SetPartyMemberWorldOrientation(slot, x, y, z).
    fn set_member_orientation(&mut self, slot: i32, orientation: [u32; 3]);
}

/// CServerExoAppInternal::UpdateMapData.
pub fn update_map_data(h: &mut (impl MapData + ?Sized)) {
    let party = h.party_count();
    let map = h.module_map();
    let (Some(count), Some(true)) = (party, map) else { return };
    for slot in 0..count {
        if let Some((position, orientation)) = h.character(slot) {
            h.set_world_point_explored(position, 1);
            h.set_member_location(slot, position);
            h.set_member_orientation(slot, orientation);
        }
    }
}

/// What reads and calls.
pub trait AreaExits {
    /// The server's players, in the list's order: each one's creature and the area
    /// it is in
    /// None where a step answers nothing.
    fn players(&mut self) -> Vec<Option<(u32, u32)>>;
    /// The area's (GetExitingObject's) = the creature's id.
    fn set_exiting_object(&mut self, area: u32, creature: u32);
    /// on the VM: the area's script `script` run with the
    /// area as the caller, 1.
    fn run_area_script(&mut self, area: u32, script: u32);
}

/// : the players leave their areas (OnExit) before a module change's saves.
pub fn players_leave_areas(h: &mut (impl AreaExits + ?Sized)) {
    for (creature, area) in h.players().into_iter().flatten() {
        h.set_exiting_object(area, creature);
        h.run_area_script(area, ON_EXIT);
    }
}

/// The module change's start time the server internal keeps: the year
/// the month, day and hour (bytes), the minute, second and millisecond (words).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MoveToTime {
    pub year: u32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u16,
    pub second: u16,
    pub millisecond: u16,
}

impl MoveToTime {
    /// The fields' offsets in the server internal, in order.
    pub const AT: [usize; 7] = [0x1_009c, 0x1_00a0, 0x1_00a1, 0x1_00a2, 0x1_00a4, 0x1_00a6, 0x1_00a8];

    #[allow(clippy::too_many_arguments)]
    pub fn set(&mut self, year: u32, month: u8, day: u8, hour: u8, minute: u16, second: u16, millisecond: u16) {
        *self = MoveToTime { year, month, day, hour, minute, second, millisecond };
    }

    /// : the seven written through their pointers.
    pub fn get(&self) -> (u32, u8, u8, u8, u16, u16, u16) {
        (self.year, self.month, self.day, self.hour, self.minute, self.second, self.millisecond)
    }

    /// The fields as the server internal holds them (the pad byte at
    /// untouched: `pad`).
    pub fn bytes(&self, pad: u8) -> [u8; 14] {
        let mut b = [0u8; 14];
        b[0..4].copy_from_slice(&self.year.to_le_bytes());
        b[4] = self.month;
        b[5] = self.day;
        b[6] = self.hour;
        b[7] = pad;
        b[8..10].copy_from_slice(&self.minute.to_le_bytes());
        b[10..12].copy_from_slice(&self.second.to_le_bytes());
        b[12..14].copy_from_slice(&self.millisecond.to_le_bytes());
        b
    }
}

// --- the host that answers from given facts -----------------------------------------------------------------

/// A step `Script` records: what the game's function would have done, in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    ResetDrive,
    Sound(u32),
    Created(String, bool),
    FreeSpace(String),
    Status(u32, u8, u32),
    Cleaned(String, bool),
    SaveState(String, String),
    Started(u32),
    Camera,
    Screenshot(String),
    Frame,
    FlagsCleared,
    Bar(i32, bool),
    LoadStep(u32, u32),
    AddDirectory(String),
    RemoveDirectory(String),
    PartyTable,
    Globals,
    FromSave,
    LoadModule(String, u32),
    Removed(String, u16),
    Explored([u32; 3]),
    Location(i32, [u32; 3]),
    Orientation(i32, [u32; 3]),
    Exiting(u32, u32),
    Script(u32, u32),
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Step::ResetDrive => write!(f, "ResetDriveAcceleration"),
            Step::Sound(m) => write!(f, "sound mode {m}"),
            Step::Created(a, r) => write!(f, "CreateDirectory2({a}) -> {}", *r as u8),
            Step::FreeSpace(a) => write!(f, "GetFreeDiskSpace({a})"),
            Step::Status(p, k, c) => write!(f, "SaveLoad_Status({p:#x}, {k}, {c})"),
            Step::Cleaned(a, r) => write!(f, "CleanDirectory({a}, 0, 0) -> {}", *r as u8),
            Step::SaveState(d, a) => write!(f, "load state {d:?} {a:?}"),
            Step::Started(k) => write!(f, "save_started({k})"),
            Step::Camera => write!(f, "SetCameraForScreenShot"),
            Step::Screenshot(p) => write!(f, "DoSaveGameScreenShot({p})"),
            Step::Frame => write!(f, "a frame drawn"),
            Step::FlagsCleared => write!(f, "= = 0"),
            Step::Bar(v, h) => write!(f, "load bar {v} (hint {})", *h as u8),
            Step::LoadStep(s, w) => write!(f, "load step {s} = {w}"),
            Step::AddDirectory(a) => write!(f, "AddResourceDirectory({a})"),
            Step::RemoveDirectory(a) => write!(f, "RemoveResourceDirectory({a})"),
            Step::PartyTable => write!(f, "LoadTableInfo"),
            Step::Globals => write!(f, "Load(GLOBALVARS)"),
            Step::FromSave => write!(f, "= 1"),
            Step::LoadModule(m, p) => write!(f, "LoadModule({m}, {p:#x})"),
            Step::Removed(n, t) => write!(f, "RemoveFile({n}, {t})"),
            Step::Explored(p) => write!(f, "SetWorldPointExplored({p:x?}, 1)"),
            Step::Location(s, p) => write!(f, "SetPartyMemberWorldLocation({s}, {p:x?})"),
            Step::Orientation(s, p) => write!(f, "SetPartyMemberWorldOrientation({s}, {p:x?})"),
            Step::Exiting(a, c) => write!(f, "area {a:#x} = {c:#x}"),
            Step::Script(a, s) => write!(f, "area {a:#x} script {s}"),
        }
    }
}

/// The facts a `Script` answers from.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// The folders CreateDirectory2 makes (a folder not listed is there already: it fails).
    pub creatable: Vec<String>,
    /// CleanDirectory's answer.
    pub cleans: bool,
    /// GetFreeDiskSpace's count, None when it doesn't answer 1.
    pub free: Option<u64>,
    pub estimate: u32,
    /// GetDirectorySize of the save's folder.
    pub folder_size: u32,
    /// Alias -> its path.
    pub aliases: Vec<(String, String)>,
    /// and the client options' autosave bit.
    pub autosave_flag: u32,
    pub autosave_option: bool,
    /// LoadModule's answer.
    pub load_module: u32,
    /// UpdateMapData's: the party's slots (None: no party), the module's map, the characters.
    pub party: Option<i32>,
    pub module_map: Option<bool>,
    pub characters: Vec<Option<([u32; 3], [u32; 3])>>,
    /// players.
    pub players: Vec<Option<(u32, u32)>>,
}

/// A host answering from `Facts`, recording every step.
#[derive(Clone, Debug, Default)]
pub struct Script {
    pub facts: Facts,
    pub steps: Vec<Step>,
}

impl Script {
    pub fn new(facts: Facts) -> Script {
        Script { facts, steps: Vec::new() }
    }
}

impl SaveGame for Script {
    fn reset_drive_acceleration(&mut self) {
        self.steps.push(Step::ResetDrive);
    }
    fn sound_mode(&mut self, mode: u32) {
        self.steps.push(Step::Sound(mode));
    }
    fn create_directory(&mut self, alias: &str) -> bool {
        let made = self.facts.creatable.iter().any(|c| c.eq_ignore_ascii_case(alias));
        self.steps.push(Step::Created(alias.into(), made));
        made
    }
    fn free_disk_space(&mut self, alias: &str) -> Option<u64> {
        self.steps.push(Step::FreeSpace(alias.into()));
        self.facts.free
    }
    fn estimated_save_size(&mut self) -> u32 {
        self.facts.estimate
    }
    fn directory_size(&mut self, _folder: &str) -> u32 {
        self.facts.folder_size
    }
    fn send_save_load_status(&mut self, player: u32, kind: u8, code: u32) {
        self.steps.push(Step::Status(player, kind, code));
    }
    fn clean_directory(&mut self, folder: &str) -> bool {
        self.steps.push(Step::Cleaned(folder.into(), self.facts.cleans));
        self.facts.cleans
    }
    fn set_save_state(&mut self, folder: &str, archive: &str) {
        self.steps.push(Step::SaveState(folder.into(), archive.into()));
    }
    fn start_load(&mut self, kind: u32) {
        self.steps.push(Step::Started(kind));
    }
    fn alias_path(&mut self, alias: &str) -> String {
        self.facts.aliases.iter().find(|(a, _)| a.eq_ignore_ascii_case(alias)).map(|(_, p)| p.clone()).unwrap_or_default()
    }
    fn camera_for_screenshot(&mut self) {
        self.steps.push(Step::Camera);
    }
    fn screenshot(&mut self, path: &str) {
        self.steps.push(Step::Screenshot(path.into()));
    }
    fn draw_frame(&mut self) {
        self.steps.push(Step::Frame);
    }
    fn clear_autosave_flags(&mut self) {
        self.steps.push(Step::FlagsCleared);
    }
}

impl LoadGame for Script {
    fn load_bar(&mut self, value: i32, hint: bool) {
        self.steps.push(Step::Bar(value, hint));
    }
    fn load_step(&mut self, step: u32, weight: u32) {
        self.steps.push(Step::LoadStep(step, weight));
    }
    fn add_resource_directory(&mut self, alias: &str) {
        self.steps.push(Step::AddDirectory(alias.into()));
    }
    fn remove_resource_directory(&mut self, alias: &str) {
        self.steps.push(Step::RemoveDirectory(alias.into()));
    }
    fn load_party_table(&mut self) {
        self.steps.push(Step::PartyTable);
    }
    fn load_globals(&mut self) {
        self.steps.push(Step::Globals);
    }
    fn set_loaded_from_save(&mut self) {
        self.steps.push(Step::FromSave);
    }
    fn clear_autosave_flags(&mut self) {
        self.steps.push(Step::FlagsCleared);
    }
    fn load_module(&mut self, module: &str, player: u32) -> u32 {
        self.steps.push(Step::LoadModule(module.into(), player));
        self.facts.load_module
    }
}

impl AutosaveChoice for Script {
    fn autosave_flag(&mut self) -> u32 {
        self.facts.autosave_flag
    }
    fn autosave_option(&mut self) -> bool {
        self.facts.autosave_option
    }
    fn clear_autosave_flags(&mut self) {
        self.steps.push(Step::FlagsCleared);
    }
}

impl RemoveFile for Script {
    fn remove_file(&mut self, name: &str, restype: u16) {
        self.steps.push(Step::Removed(name.into(), restype));
    }
}

impl MapData for Script {
    fn party_count(&mut self) -> Option<i32> {
        self.facts.party
    }
    fn module_map(&mut self) -> Option<bool> {
        self.facts.module_map
    }
    fn character(&mut self, slot: i32) -> Option<([u32; 3], [u32; 3])> {
        usize::try_from(slot).ok().and_then(|s| self.facts.characters.get(s).copied().flatten())
    }
    fn set_world_point_explored(&mut self, position: [u32; 3], _radius: u32) {
        self.steps.push(Step::Explored(position));
    }
    fn set_member_location(&mut self, slot: i32, position: [u32; 3]) {
        self.steps.push(Step::Location(slot, position));
    }
    fn set_member_orientation(&mut self, slot: i32, orientation: [u32; 3]) {
        self.steps.push(Step::Orientation(slot, orientation));
    }
}

impl AreaExits for Script {
    fn players(&mut self) -> Vec<Option<(u32, u32)>> {
        self.facts.players.clone()
    }
    fn set_exiting_object(&mut self, area: u32, creature: u32) {
        self.steps.push(Step::Exiting(area, creature));
    }
    fn run_area_script(&mut self, area: u32, script: u32) {
        self.steps.push(Step::Script(area, script));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_game_pops_sound_mode_on_early_failures_and_saturates_free_space() {
        // Disk short: pops SOUND_POP before returning 0.
        let mut s = Script::new(Facts { free: Some(100), estimate: 500, folder_size: 50, ..Facts::default() });
        assert_eq!(save_game(&mut s, 2, "Game1", 7), 0);
        assert_eq!(s.steps.last(), Some(&Step::Sound(SOUND_POP)));

        // Huge free space + folder_size must not wrap around to a small number.
        let mut s = Script::new(Facts {
            free: Some(u64::MAX - 10),
            estimate: 1000,
            folder_size: 500,
            creatable: vec!["SAVES:000002 - Game1".into()],
            ..Facts::default()
        });
        assert_eq!(save_game(&mut s, 2, "Game1", 7), 1);

        // Create + clean both fail: pops SOUND_POP before returning 0.
        let mut s = Script::new(Facts { cleans: false, ..Facts::default() });
        assert_eq!(save_game(&mut s, 2, "Game1", 7), 0);
        assert_eq!(s.steps.last(), Some(&Step::Sound(SOUND_POP)));
    }

    #[test]
    fn non_numeric_modulesave_cells_do_not_parse_as_zero_and_wipe_group_zero() {
        struct MiniTable;
        impl Table for MiniTable {
            fn row_count(&self) -> i32 { 2 }
            fn cell(&self, row: Row, col: &str) -> Option<String> {
                match (row, col) {
                    (Row::Label("201tel"), DELETE_SAVE_GROUP) => Some("none".into()),
                    (Row::Index(0), SAVE_GROUP) => Some("0".into()),
                    (Row::Index(0), MODULE_NAME) => Some("101per".into()),
                    (Row::Index(1), SAVE_GROUP) => Some("****".into()),
                    (Row::Index(1), MODULE_NAME) => Some("102per".into()),
                    _ => None,
                }
            }
        }
        assert_eq!(scan_i_strict("none"), None);
        assert_eq!(scan_i_strict("****"), None);
        assert_eq!(scan_i_strict("0"), Some(0));
        assert_eq!(scan_i_strict("-0x10"), Some(-16));
        assert!(save_group_cleanup(&MiniTable, "201tel").is_empty());
    }
}
