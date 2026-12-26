//! The steps a save runs once SaveGame has made its folder, the transition's
//! autosave (DoPCAutosave), what an autosave's savenfo.res carries (the autosave params and the
//! status summary), and the module's own savers the steps reach ( "The save's
//! orchestration").
//!
//! - `autosave_info`: DoPCAutosave's savenfo.res: AREANAME (modulesave.2da's AreaName on the
//! module's row, through the talk table; "" without one), LASTMODULE (the next module)
//! TIMEPLAYED, CHEATUSED, PCAUTOSAVE 1, SCREENSHOT (`screenshot_resref`), TIMESTAMP, PCNAME
//! SAVENUMBER, GAMEPLAYHINT, STORYHINT0..9, AUTOSAVEPARAMS (`autosave_params_fields`), the
//! portraits; no SAVEGAMENAME and no LIVE fields.
//! - `screenshot_resref`: loadscreens.2da's BMPResRef on the module's row; without one
//! "load_<module>" when a TGA (3) or TPC (0xbbf) of that name exists, else the DEFAULT row's.

use std::fmt;

use crate::save_game::{self, AUTOSAVE, AUTOSAVE_NUMBER, GAME_IN_PROGRESS, Row, SAVES, SEPARATOR, SOUND_POP, Table};

/// Legacy savenfo.res GFF schema slot upper bound (LIVE1..=LIVE6, always empty on PC).
const SAVENFO_LIVE_SLOTS: i32 = 7;


/// savenfo.res: its name in the folder, the GFF's type and version
/// and WriteGFFFile's type (0:.res).
pub const INFO_NAME: &str = "savenfo";
pub const INFO_TYPE: &str = "NFO ";
pub const GFF_VERSION: &str = "V2.0";
pub const RES: u16 = 0;
/// SAVEGAME.sav's version.
pub const ARCHIVE_VERSION: &str = "MOD V1.0";
/// ImportFiles' range of the bar, and its "every type" (-1).
pub const IMPORT_BAR: (i32, i32) = (30, 60);
pub const IMPORT_EVERY_TYPE: i32 = -1;
pub const SAVE_BAR: [i32; 8] = [0, 5, 10, 15, 20, 25, 30, 100];
/// DoPCAutosave's: each is the load step's share times these, over 100.
pub const AUTOSAVE_BAR: [i32; 8] = [0, 5, 10, 15, 20, 25, 30, 100];
/// ShowLoadScreen's (fade, music, saving) both save paths use, and HideLoadScreen's
/// uses.
pub const SHOW: (bool, bool, bool) = (false, true, true);
pub const HIDE: (bool, bool, bool) = (false, true, false);
/// The world's fade in after a save: StartGlobalFade(1, 0.5, 1.0, black).
pub const FADE_IN: (f32, f32) = (0.5, 1.0);
/// The pifo copy: from "TEMP:pifo" to the folder + "\" + "pifo", an IFO.
pub const PIFO_FROM: &str = "TEMP:pifo";
pub const PIFO_NAME: &str = "pifo";
pub const IFO: u16 = 2014;
pub const COPY_ANY: u16 = 0xffff;
pub const BMP_RESREF: &str = "BMPResRef";
pub const LOAD_FORMAT: &str = "load_";
pub const DEFAULT_ROW: &str = "DEFAULT";
pub const TGA: u16 = 3;
pub const TPC: u16 = 0xbbf;
pub const AREA_NAME: &str = "AreaName";
pub const REPUTE: &str = "GAMEINPROGRESS:REPUTE";
pub const FAC: u16 = 0x7f6;
pub const PLAYER: &str = "Player";
pub const BIC: u16 = 0x7df;
pub const LIMBO_LIST: &str = "Creature List";
pub const LIMBO_STRUCT: u32 = 4;
pub const MODULE_IFO: &str = "Module";

/// A savenfo.res field's value as CResGFF's writers take it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Byte(u8),
    Word(u16),
    Dword(u32),
    Int(i32),
    Dword64(u64),
    /// WriteFieldCExoString: the text's bytes.
    String(Vec<u8>),
    /// WriteFieldCResRef: the name's bytes (at most 16).
    ResRef(Vec<u8>),
    /// AddStructToStruct(label, id) and the fields written into it.
    Struct(u32, Vec<Field>),
}

/// A field: its label and value, in the order the writer adds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub label: String,
    pub value: Value,
}

impl Field {
    pub fn new(label: impl Into<String>, value: Value) -> Field {
        Field { label: label.into(), value }
    }
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.value {
            Value::Byte(v) => write!(f, "{} BYTE {v}", self.label),
            Value::Word(v) => write!(f, "{} WORD {v}", self.label),
            Value::Dword(v) => write!(f, "{} DWORD {v}", self.label),
            Value::Int(v) => write!(f, "{} INT {v}", self.label),
            Value::Dword64(v) => write!(f, "{} DWORD64 {v}", self.label),
            Value::String(s) => write!(f, "{} STRING {:?}", self.label, String::from_utf8_lossy(s)),
            Value::ResRef(s) => write!(f, "{} RESREF {:?}", self.label, String::from_utf8_lossy(s)),
            Value::Struct(id, fields) => write!(f, "{} STRUCT {id} ({} fields)", self.label, fields.len()),
        }
    }
}

/// The text after the first ':' of a module's resource name ( Find(':', 0) and
/// Right(strlen - pos - 1)), all of it without one.
pub fn after_first_colon(name: &str) -> &str {
    match name.find(':') {
        Some(i) => &name[i + 1..],
        None => name,
    }
}

/// A DoPCAutosave bar value: the load step's share times `k`, over 100 (`imul`, `cdq`, `idiv`).
pub fn share(step: u8, k: i32) -> i32 {
    (i32::from(step) * k) / 100
}

// --- the client's part of a save --------------------------------------------------------------------

/// The client calls the save paths make between their steps: presentation the server's work
/// doesn't depend on (a host without a client leaves them).
#[derive(Clone, Debug, PartialEq)]
pub enum Client {
    /// : the load screen's module (its picture).
    LoadScreenModule(String),
    /// SetLoadScreenHint(GetNextLoadScreenHintSTRREF(module, 0)).
    LoadScreenHint(String),
    ShowLoadScreen(bool, bool, bool),
    HideLoadScreen(bool, bool, bool),
    /// : SetLoadBarProgress.
    Bar(i32, bool),
    /// The GUI manager's.
    GuiUpdate,
    /// UpdateScreen(1/30, 0, 0).
    UpdateScreen,
    /// CClientExoAppInternal::UpdateRumble(0) and CExoInput::PauseRumble.
    UpdateRumble,
    PauseRumble,
    /// The in-game GUI after a save: unless its, StartGlobalFade(1, 0.5, 1.0, black), or
    /// = 1 when a conversation holds the world fade.
    ResumeWorld,
    /// SetCanSendDialog(on).
    CanSendDialog(bool),
    /// void_return_this+4 on the input.
    InputNoOp,
    /// CGuiInGame::SetGlobalUnpauseableState(state).
    Unpauseable(u32),
    /// The client module's area's StartSounds.
    StartSounds,
}

/// The values a savenfo.res takes, asked in the game's order ( and DoPCAutosave's
/// share them).
pub trait InfoValues {
    /// The player's area's name (CExoLocString::GetString(area, the client object's
    /// language +8, 0)).
    fn area_name(&mut self) -> Vec<u8>;
    /// CSWPartyTable::GetTotalPlayedSeconds.
    fn played_seconds(&mut self) -> u32;
    fn cheat_flags(&mut self) -> u8;
    fn save_name(&mut self) -> Vec<u8>;
    /// : the local clock as a FILETIME.
    fn timestamp(&mut self) -> u64;
    /// The party table's.
    fn pc_name(&mut self) -> Vec<u8>;
    fn save_number(&mut self) -> u32;
    fn gameplay_hint(&mut self) -> u8;
    /// CClientExoApp::GetStoryHint(i).
    fn story_hint(&mut self, i: u32) -> u8;
    /// : the client's live content name for the slot.
    fn live_content(&mut self, slot: i32) -> Vec<u8> {
        let _ = slot;
        Vec::new()
    }
    /// CExoAliasList::GetAliasPath(alias, 0).
    fn alias_path(&mut self, alias: &str) -> String {
        let _ = alias;
        String::new()
    }
    /// The client party's slots: each one's portrait when it has a server creature.
    fn portraits(&mut self) -> Vec<Option<Vec<u8>>>;
}

/// What the save's steps ask of the server, the client and the files. The `Client` calls default
/// to nothing; the values a savenfo.res takes are asked in the game's order.
pub trait SaveSteps: InfoValues {
    /// A client call (`Client`).
    fn client(&mut self, call: Client) {
        let _ = call;
    }
    /// CExoTimers::GetLowResolutionTimer (read and not used).
    fn timer(&mut self) {}
    /// (the load bar's stall event message, through GetSWSMessage).
    fn stall_event(&mut self, flag: u8) {
        let _ = flag;
    }
    /// CSWSMessage::SendServerToPlayerLoadBar_EndStallEvent(2, 0).
    fn end_stall_event(&mut self) {}
    /// : the sound mixer's mode pushed, 0 popped.
    fn sound_mode(&mut self, mode: u32) {
        let _ = mode;
    }
    /// CServerExoAppInternal::GetModule's : the module's resource name.
    fn module_resource_name(&mut self) -> String;
    fn save_state(&mut self) -> (String, String);
    /// : the module's state into GAMEINPROGRESS:.
    fn save_module_state(&mut self);
    /// : UpdateMembers and UpdateInventory when `update`, then
    /// SaveTableInfo(folder).
    fn save_party(&mut self, folder: &str, update: bool);
    /// CSWGlobalVariableTable::Save(folder).
    fn save_globals(&mut self, folder: &str);
    fn player_file_flag(&mut self) -> bool {
        false
    }
    fn save_player_file(&mut self, folder: &str) {
        let _ = folder;
    }
    /// The CResGFF built and WriteGFFFile(path, type).
    fn write_info(&mut self, path: &str, restype: u16, fields: &[Field]);
    /// CERFFile::Create(path), SetVersion("MOD V1.0"), WriteHeader, WriteStringTable.
    fn create_archive(&mut self, path: &str);
    /// CERFFile::ImportFiles: every file of the folder.
    fn import_files(&mut self, folder: &str, bar: (i32, i32));
    fn finish_archive(&mut self, path: &str, read_back: bool);
    /// The load state's is 1 already.
    fn save_state_done(&mut self) -> bool {
        true
    }
    /// = 1.
    fn end_save_state(&mut self) {}
}

/// savenfo.res fields (see the module docs), asking the host in the game's order.
pub fn save_info(h: &mut (impl InfoValues + ?Sized), module: &str) -> Vec<Field> {
    let mut f = Vec::with_capacity(40);
    f.push(Field::new("AREANAME", Value::String(h.area_name())));
    f.push(Field::new("LASTMODULE", Value::String(module.as_bytes().to_vec())));
    f.push(Field::new("TIMEPLAYED", Value::Dword(h.played_seconds())));
    f.push(Field::new("CHEATUSED", Value::Byte(h.cheat_flags())));
    f.push(Field::new("SAVEGAMENAME", Value::String(h.save_name())));
    f.push(Field::new("TIMESTAMP", Value::Dword64(h.timestamp())));
    f.push(Field::new("PCNAME", Value::String(h.pc_name())));
    f.push(Field::new("SAVENUMBER", Value::Dword(h.save_number())));
    f.push(Field::new("GAMEPLAYHINT", Value::Byte(h.gameplay_hint())));
    for i in 0..10 {
        f.push(Field::new(format!("STORYHINT{i}"), Value::Byte(h.story_hint(i))));
    }
    let mut live = 0u8;
    for slot in 1..SAVENFO_LIVE_SLOTS {
        let label = format!("LIVE{slot}");
        f.push(Field::new(label.clone(), Value::String(h.live_content(slot))));
        if !h.alias_path(&label).is_empty() {
            live |= 1 << (slot - 1);
        }
    }
    f.push(Field::new("LIVECONTENT", Value::Byte(live)));
    portraits(&mut f, h.portraits());
    f
}

/// "%s%d" of "PORTRAIT" and the slot, for each slot with a server creature.
fn portraits(f: &mut Vec<Field>, slots: Vec<Option<Vec<u8>>>) {
    for (slot, p) in slots.into_iter().enumerate() {
        if let Some(p) = p {
            f.push(Field::new(format!("PORTRAIT{slot}"), Value::ResRef(p)));
        }
    }
}

/// The savenfo.res path: the folder, "\" and "savenfo".
pub fn info_path(folder: &str) -> String {
    format!("{folder}{SEPARATOR}{INFO_NAME}")
}

/// : the save's steps.
pub fn save_steps(h: &mut (impl SaveSteps + ?Sized)) {
    let resource = h.module_resource_name();
    let module = after_first_colon(&resource).to_string();
    h.client(Client::LoadScreenModule(module.clone()));
    h.client(Client::LoadScreenHint(module.clone()));
    h.client(Client::ShowLoadScreen(SHOW.0, SHOW.1, SHOW.2));
    h.client(Client::Bar(SAVE_BAR[0], false));
    h.client(Client::GuiUpdate);
    h.client(Client::UpdateScreen);
    h.timer();
    let (folder, archive) = h.save_state();
    h.stall_event(0);
    h.save_module_state();
    bar(h, SAVE_BAR[1]);
    h.save_party(&folder, true);
    bar(h, SAVE_BAR[2]);
    h.save_globals(&folder);
    bar(h, SAVE_BAR[3]);
    if h.player_file_flag() {
        h.save_player_file(&folder);
    }
    bar(h, SAVE_BAR[4]);
    let fields = save_info(h, &module);
    h.write_info(&info_path(&folder), RES, &fields);
    bar(h, SAVE_BAR[5]);
    h.create_archive(&archive);
    bar(h, SAVE_BAR[6]);
    h.import_files(GAME_IN_PROGRESS, IMPORT_BAR);
    h.finish_archive(&archive, true);
    h.timer();
    bar(h, SAVE_BAR[7]);
    h.sound_mode(SOUND_POP);
    h.client(Client::HideLoadScreen(HIDE.0, HIDE.1, HIDE.2));
    h.client(Client::ResumeWorld);
    h.client(Client::CanSendDialog(true));
    h.client(Client::InputNoOp);
    h.client(Client::Unpauseable(0));
    h.client(Client::StartSounds);
    if !h.save_state_done() {
        h.end_save_state();
        h.stall_event(1);
        h.end_stall_event();
    }
}

/// SetLoadBarProgress(value, 0) and UpdateScreen.
fn bar(h: &mut (impl SaveSteps + ?Sized), value: i32) {
    h.client(Client::Bar(value, false));
    h.client(Client::UpdateScreen);
}

// --- DoPCAutosave ----------------------------------------------------------------------------------------

/// The autosave params a transition autosave's savenfo.res carries ( object, 0x80
/// bytes): what loading it needs to start the module the way StartNewModule would.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutosaveParams {
    /// +0: the module's load music (GetLoadMusicByModuleName).
    pub load_music: Vec<u8>,
    /// +8: the move's start waypoint (GetMoveToModuleStartWaypoint).
    pub start_waypoint: Vec<u8>,
    pub movies: [Vec<u8>; 6],
    pub year: u32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u16,
    pub second: u16,
    pub millisecond: u16,
    pub pause_day: u32,
    pub pause_time: u32,
    /// : the in-game GUI's status summary (GetStatusSummary, 10 DWORDs).
    pub status: [u32; 10],
}

impl AutosaveParams {
    pub fn new() -> AutosaveParams {
        let mut p = AutosaveParams::default();
        p.reset();
        p
    }

    /// : every field emptied (the strings "", +8 twice; the rest 0, the status
    /// summary's 0x28 bytes by memset).
    pub fn reset(&mut self) {
        self.start_waypoint.clear();
        self.load_music.clear();
        self.start_waypoint.clear();
        for m in &mut self.movies {
            m.clear();
        }
        self.year = 0;
        self.month = 0;
        self.day = 0;
        self.hour = 0;
        self.minute = 0;
        self.second = 0;
        self.millisecond = 0;
        self.pause_day = 0;
        self.pause_time = 0;
        self.status = [0; 10];
    }
}

/// Global::LoadFromGFF: the params' fields, STATUSSUMMARY last.
pub fn autosave_params_fields(p: &AutosaveParams) -> Vec<Field> {
    let mut f = vec![Field::new("LOADMUSIC", Value::String(p.load_music.clone())), Field::new("STARTWAYPOINT", Value::String(p.start_waypoint.clone()))];
    for (i, m) in p.movies.iter().enumerate() {
        f.push(Field::new(format!("MOVIE{}", i + 1), Value::String(m.clone())));
    }
    f.push(Field::new("TIME_YEAR", Value::Dword(p.year)));
    f.push(Field::new("TIME_MONTH", Value::Byte(p.month)));
    f.push(Field::new("TIME_DAY", Value::Byte(p.day)));
    f.push(Field::new("TIME_HOUR", Value::Byte(p.hour)));
    f.push(Field::new("TIME_MINUTE", Value::Word(p.minute)));
    f.push(Field::new("TIME_SECOND", Value::Word(p.second)));
    f.push(Field::new("TIME_MILLISECOND", Value::Word(p.millisecond)));
    f.push(Field::new("TIME_PAUSEDAY", Value::Dword(p.pause_day)));
    f.push(Field::new("TIME_PAUSETIME", Value::Dword(p.pause_time)));
    f.push(Field::new("STATUSSUMMARY", Value::Struct(0, status_summary_fields(&p.status))));
    f
}

/// CStatusSummary::SaveToGFF over the summary's 10 DWORDs.
pub fn status_summary_fields(s: &[u32; 10]) -> Vec<Field> {
    let bit = |b: u32| Value::Byte(((s[0] >> b) & 1) as u8);
    let int = |i: usize| Value::Int(s[i] as i32);
    vec![
        Field::new("DISPLAYSPENDING", bit(0)),
        Field::new("ITEMRECEIVED", bit(2)),
        Field::new("ITEMLOST", bit(3)),
        Field::new("JOURNAL", bit(4)),
        Field::new("LIGHTSHIFT", Value::Byte(s[1] as u8)),
        Field::new("DARKSHIFT", Value::Byte((s[1] >> 8) as u8)),
        Field::new("CREDITS", int(2)),
        Field::new("CREDITSNET", bit(10)),
        Field::new("XP", int(3)),
        Field::new("STEALTHXP", int(4)),
        Field::new("SOUNDPENDING", bit(1)),
        Field::new("LEVELUPSOUND", bit(5)),
        Field::new("NEWQUESTSOUND", bit(6)),
        Field::new("COMPLETESOUND", bit(7)),
        Field::new("DARKALIGNSOUND", bit(8)),
        Field::new("LIGHTALIGNSOUND", bit(9)),
        Field::new("SUPPRESSED", int(5)),
        Field::new("INFGAIN", int(6)),
        Field::new("INFLOST", int(7)),
        Field::new("MAXFPGAIN", int(8)),
        Field::new("MAXFPLOST", int(9)),
    ]
}

/// What DoPCAutosave asks besides the save steps' values: the folder's making, the tables, the
/// module change's state, the clock, the pifo copy.
pub trait Autosave: SaveSteps {
    /// CExoResMan::CreateDirectory2(alias): false when it fails.
    fn create_directory(&mut self, alias: &str) -> bool;
    /// CExoResMan::CleanDirectory(folder, 0, 0) (its answer unread here).
    fn clean_directory(&mut self, folder: &str);
    /// CClientExoApp::GetLoadStep(0) (a byte).
    fn load_step(&mut self) -> u8;
    /// CSWPartyTable::SaveTableInfo(folder).
    fn save_party_table(&mut self, folder: &str);
    /// The talk table's text for a strref (CTlkTable::GetSimpleString).
    fn talk(&mut self, strref: i32) -> Vec<u8>;
    /// loadscreens.2da.
    fn load_screens(&mut self) -> Option<&dyn Table>;
    /// CExoResMan::Exists(CResRef(name), type, 0).
    fn exists(&mut self, resref: &str, restype: u16) -> bool;
    /// GetLoadMusicByModuleName(module).
    fn load_music(&mut self, module: &str) -> Vec<u8>;
    /// CClientExoApp::GetMoveToModuleMovies (copied).
    fn move_movies(&mut self) -> Vec<Vec<u8>>;
    /// GetWorldTime: (day, time of day).
    fn world_time(&mut self) -> (u32, u32);
    /// CWorldTimer::ConvertFromTimeOfDay(time): (hour, minute, second, millisecond).
    fn time_of_day(&mut self, time: u32) -> (u32, u32, u32, u32);
    fn module_date(&mut self) -> (u32, u32, u32, u32);
    /// CServerExoApp::GetMoveToModuleStartWaypoint.
    fn start_waypoint(&mut self) -> Vec<u8>;
    /// CGuiInGame::GetStatusSummary.
    fn status_summary(&mut self) -> [u32; 10];
    /// CExoResMan::FileCopy(from, to, type, 0xffff).
    fn copy_file(&mut self, from: &str, to: &str, restype: u16);
}

/// DoPCAutosave's SCREENSHOT: loadscreens.2da's BMPResRef on the module's row, else
/// "load_<module>" when it exists as a TGA or TPC, else the DEFAULT row's BMPResRef (the text
/// GetCExoStringEntry leaves when even that has none: "load_<module>").
pub fn screenshot_resref(h: &mut (impl Autosave + ?Sized), module: &str) -> Vec<u8> {
    if let Some(t) = h.load_screens()
        && let Some(v) = t.string_entry(Row::Label(module), BMP_RESREF)
    {
        return v.into_bytes();
    }
    let name = format!("{LOAD_FORMAT}{module}");
    if h.exists(&name, TGA) || h.exists(&name, TPC) {
        return name.into_bytes();
    }
    match h.load_screens().and_then(|t| t.string_entry(Row::Label(DEFAULT_ROW), BMP_RESREF)) {
        Some(v) => v.into_bytes(),
        None => name.into_bytes(),
    }
}

/// DoPCAutosave's savenfo.res, asking in its order (the params filled between the hints and the
/// portraits).
pub fn autosave_info(h: &mut (impl Autosave + ?Sized), modulesave: Option<&dyn Table>, module: &str) -> (Vec<Field>, AutosaveParams) {
    let area = match modulesave.and_then(|t| t.int_entry(Row::Label(module), AREA_NAME)) {
        Some(strref) => h.talk(strref),
        None => Vec::new(),
    };
    let screenshot = screenshot_resref(h, module);
    let mut f = Vec::with_capacity(40);
    f.push(Field::new("AREANAME", Value::String(area)));
    f.push(Field::new("LASTMODULE", Value::String(module.as_bytes().to_vec())));
    f.push(Field::new("TIMEPLAYED", Value::Dword(h.played_seconds())));
    f.push(Field::new("CHEATUSED", Value::Byte(h.cheat_flags())));
    f.push(Field::new("PCAUTOSAVE", Value::Byte(1)));
    f.push(Field::new("SCREENSHOT", Value::String(screenshot)));
    f.push(Field::new("TIMESTAMP", Value::Dword64(h.timestamp())));
    f.push(Field::new("PCNAME", Value::String(h.pc_name())));
    f.push(Field::new("SAVENUMBER", Value::Dword(h.save_number())));
    f.push(Field::new("GAMEPLAYHINT", Value::Byte(h.gameplay_hint())));
    for i in 0..10 {
        f.push(Field::new(format!("STORYHINT{i}"), Value::Byte(h.story_hint(i))));
    }
    let mut p = AutosaveParams::new();
    p.load_music = h.load_music(module);
    let movies = h.move_movies();
    for (i, m) in p.movies.iter_mut().enumerate() {
        *m = movies.get(i).cloned().unwrap_or_default();
    }
    let (day, time) = h.world_time();
    let (_hour, minute, second, millisecond) = h.time_of_day(time);
    let (year, month, mday, hour) = h.module_date();
    p.year = year;
    p.month = month as u8;
    p.day = mday as u8;
    p.hour = hour as u8;
    p.minute = minute as u16;
    p.second = second as u16;
    p.millisecond = millisecond as u16;
    p.pause_day = day;
    p.pause_time = time;
    p.start_waypoint = h.start_waypoint();
    p.status = h.status_summary();
    f.push(Field::new("AUTOSAVEPARAMS", Value::Struct(0, autosave_params_fields(&p))));
    (f, p)
}

/// The autosave's folder: "SAVES:000001 - AUTOSAVE".
pub fn autosave_folder() -> String {
    save_game::saves_folder(AUTOSAVE_NUMBER, AUTOSAVE)
}

/// CServerExoAppInternal::DoPCAutosave(module, modulesave).
pub fn pc_autosave(h: &mut (impl Autosave + ?Sized), modulesave: Option<&dyn Table>, module: &str) {
    h.client(Client::LoadScreenModule(module.to_string()));
    h.client(Client::LoadScreenHint(module.to_string()));
    h.client(Client::ShowLoadScreen(SHOW.0, SHOW.1, SHOW.2));
    h.client(Client::Bar(0, false));
    h.client(Client::UpdateRumble);
    h.client(Client::PauseRumble);
    frame(h);
    h.create_directory(SAVES);
    let folder = autosave_folder();
    if !h.create_directory(&folder) {
        h.clean_directory(&folder);
    }
    let step = h.load_step();
    autosave_bar(h, step, AUTOSAVE_BAR[1]);
    h.save_party_table(&folder);
    autosave_bar(h, step, AUTOSAVE_BAR[2]);
    h.save_globals(&folder);
    autosave_bar(h, step, AUTOSAVE_BAR[3]);
    let folder = format!("{folder}{SEPARATOR}");
    let path = format!("{folder}{INFO_NAME}");
    let (mut fields, _params) = autosave_info(h, modulesave, module);
    autosave_bar(h, step, AUTOSAVE_BAR[4]);
    portraits(&mut fields, h.portraits());
    autosave_bar(h, step, AUTOSAVE_BAR[5]);
    h.write_info(&path, RES, &fields);
    let archive = format!("{folder}{}", save_game::SAVEGAME);
    h.create_archive(&archive);
    h.client(Client::Bar(share(step, AUTOSAVE_BAR[6]), false));
    h.client(Client::UpdateScreen);
    h.import_files(GAME_IN_PROGRESS, (share(step, IMPORT_BAR.0), share(step, IMPORT_BAR.1)));
    h.finish_archive(&archive, false);
    h.copy_file(PIFO_FROM, &format!("{folder}{PIFO_NAME}"), IFO);
    autosave_bar(h, step, AUTOSAVE_BAR[7]);
}

/// The GUI manager's update and UpdateScreen.
fn frame(h: &mut (impl SaveSteps + ?Sized)) {
    h.client(Client::GuiUpdate);
    h.client(Client::UpdateScreen);
}

/// DoPCAutosave's bar: the share's value, and a frame.
fn autosave_bar(h: &mut (impl SaveSteps + ?Sized), step: u8, k: i32) {
    h.client(Client::Bar(share(step, k), false));
    frame(h);
}

// --- the module's savers the save reaches ---------------------------------------------------------------------

/// calls.
pub trait ModuleIfo {
    /// : the player list into module.ifo.
    fn save_player_list(&mut self, folder: &str);
    /// on the archive.
    fn add_to_archive(&mut self, name: &str, restype: u16, keep: u32);
    /// The CResGFF's deleting destructor and the struct freed.
    fn free_gff(&mut self);
}

/// : module.ifo finished and put into the module's archive.
pub fn save_module_ifo(h: &mut (impl ModuleIfo + ?Sized), folder: &str) -> u32 {
    h.save_player_list(folder);
    h.add_to_archive(MODULE_IFO, IFO, 1);
    h.free_gff();
    1
}

/// The GFF writer the module's own files go through (CResGFF's calls in game terms).
pub trait GffFile {
    /// operator new(0xa0) and CResGFF's constructor, a zeroed 4-byte struct, CreateGFFFile(struct,
    /// type, "V2.0"): its answer.
    fn create(&mut self, file_type: &str) -> u32;
    /// AddList(list, struct, label), the list then filled by `then` (a saver of the game's).
    fn add_list(&mut self, label: &str, then: Filler);
    /// A field written into the top struct.
    fn write_field(&mut self, field: &Field);
    /// SaveCreature(gff, struct) of the creature the saver is about.
    fn save_creature(&mut self);
    /// WriteGFFFile(name, type).
    fn write_file(&mut self, name: &str, restype: u16);
    /// The CResGFF's deleting destructor and the struct freed (operator delete).
    fn free(&mut self);
}

/// What fills a list `GffFile::add_list` made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filler {
    /// CFactionManager::SaveFactions(gff, list).
    Factions,
    /// CFactionManager::SaveReputations(gff, list).
    Reputations,
}

/// : GAMEINPROGRESS:REPUTE.fac.
pub fn save_repute(h: &mut (impl GffFile + ?Sized)) {
    if h.create("FAC ") == 1 {
        h.add_list("FactionList", Filler::Factions);
        h.add_list("RepList", Filler::Reputations);
        h.write_file(REPUTE, FAC);
    }
    h.free();
}

/// values: the player's community name (CSWSPlayer::GetPlayerName), whether it
/// is the primary player and the creature's id.
pub struct PlayerFile {
    pub community_name: Vec<u8>,
    pub primary: u8,
    pub creature: u32,
}

/// : the player's Player.bic in the save's folder.
pub fn save_player_file(h: &mut (impl GffFile + ?Sized), player: &PlayerFile, folder: &str) {
    if h.create("BIC ") != 0 {
        h.write_field(&Field::new("Mod_CommntyName", Value::String(player.community_name.clone())));
        h.write_field(&Field::new("Mod_IsPrimaryPlr", Value::Byte(player.primary)));
        h.write_field(&Field::new("ObjectId", Value::Dword(player.creature)));
        h.save_creature();
        h.write_file(&format!("{folder}{SEPARATOR}{PLAYER}"), BIC);
    }
    h.free();
}

/// calls.
pub trait AreaFiles {
    /// The resource manager's "Module" IFO (GetResObject) and : the names
    /// of its list of that type (None: no list).
    fn names(&mut self, restype: u16) -> Option<Vec<String>>;
    /// GetResObject(name, type): whether the resource manager holds it; when it doesn't, a new
    /// CResGFF of that type (keep 1) or CRes (keep 0) set as it (SetResObject), freed after.
    fn held(&mut self, name: &str, restype: u16) -> bool;
    fn make(&mut self, name: &str, restype: u16, keep: u32) -> bool;
    /// CRes::Demand: false when it fails.
    fn demand(&mut self, name: &str, restype: u16) -> bool;
    /// on the archive, then CRes::Release.
    fn add_to_archive(&mut self, name: &str, restype: u16, keep: u32);
    /// ReleaseResObject (and the made resource's deleting destructor).
    fn release(&mut self, name: &str, restype: u16, made: bool);
}

/// : 1, or 0 when a resource couldn't be had or demanded.
pub fn save_area_files(h: &mut (impl AreaFiles + ?Sized), restype: u16, keep: u32) -> u32 {
    let mut answer = 1;
    let Some(names) = h.names(restype) else { return answer };
    for name in names {
        let made = !h.held(&name, restype);
        if made && !h.make(&name, restype, keep) {
            answer = 0;
            continue;
        }
        if h.demand(&name, restype) {
            h.add_to_archive(&name, restype, keep);
        } else {
            answer = 0;
        }
        h.release(&name, restype, made);
    }
    answer
}

pub trait Limbo {
    /// The ids, in the array's order.
    fn limbo_ids(&mut self) -> Vec<u32>;
    /// CGameObjectArray::GetGameObject(id) finds it.
    fn found(&mut self, id: u32) -> bool;
    /// AddListElement(struct 4), WriteFieldDWORD(the creature's +4, "ObjectId") and SaveCreature.
    fn save_element(&mut self, id: u32);
}

/// : module.ifo's "Creature List" (the creatures in limbo). Returns the ids written.
pub fn save_limbo_creatures(h: &mut (impl Limbo + ?Sized)) -> Vec<u32> {
    let mut written = Vec::new();
    for id in h.limbo_ids() {
        if h.found(id) {
            h.save_element(id);
            written.push(id);
        }
    }
    written
}

// --- the host that answers from given facts -------------------------------------------------------------------

/// A step `Steps` records.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Client(Client),
    Timer,
    Stall(u8),
    EndStall,
    Sound(u32),
    ModuleState,
    Party(String, bool),
    PartyTable(String),
    Globals(String),
    PlayerFile(String),
    Info(String, u16),
    Created(String, bool),
    Cleaned(String),
    Archive(String),
    Import(String, (i32, i32)),
    Finish(String, bool),
    Copy(String, String, u16),
    EndState,
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Step::Client(c) => write!(f, "{c:?}"),
            Step::Timer => write!(f, "GetLowResolutionTimer"),
            Step::Stall(b) => write!(f, "stall_event({b})"),
            Step::EndStall => write!(f, "EndStallEvent(2, 0)"),
            Step::Sound(m) => write!(f, "sound mode {m}"),
            Step::ModuleState => write!(f, "save_module_state"),
            Step::Party(d, u) => write!(f, "save_party({d}, {})", *u as u8),
            Step::PartyTable(d) => write!(f, "SaveTableInfo({d})"),
            Step::Globals(d) => write!(f, "globals Save({d})"),
            Step::PlayerFile(d) => write!(f, "save_player_file({d})"),
            Step::Info(p, t) => write!(f, "WriteGFFFile({p}, {t})"),
            Step::Created(a, r) => write!(f, "CreateDirectory2({a}) -> {}", *r as u8),
            Step::Cleaned(a) => write!(f, "CleanDirectory({a}, 0, 0)"),
            Step::Archive(p) => write!(f, "CERFFile::Create({p})"),
            Step::Import(d, (a, b)) => write!(f, "ImportFiles({d}, -1, {a}, {b})"),
            Step::Finish(p, r) => write!(f, "CERFFile::Finish({p}){}", if *r { ", read back" } else { "" }),
            Step::Copy(a, b, t) => write!(f, "FileCopy({a}, {b}, {t})"),
            Step::EndState => write!(f, "load state = 1"),
        }
    }
}

/// What `Steps` answers.
#[derive(Debug, Default)]
pub struct Facts {
    pub module: String,
    pub folder: String,
    pub archive: String,
    pub player_file: bool,
    pub area_name: Vec<u8>,
    pub played: u32,
    pub cheat: u8,
    pub save_name: Vec<u8>,
    pub timestamp: u64,
    pub pc_name: Vec<u8>,
    pub number: u32,
    pub gameplay_hint: u8,
    pub story_hints: [u8; 10],
    pub live: Vec<(i32, Vec<u8>)>,
    pub aliases: Vec<(String, String)>,
    pub portraits: Vec<Option<Vec<u8>>>,
    pub state_done: bool,
    // DoPCAutosave's.
    pub creatable: Vec<String>,
    pub load_step: u8,
    pub talk: Vec<(i32, Vec<u8>)>,
    pub load_screens: Option<tsl_formats::twoda::TwoDA>,
    pub resources: Vec<(String, u16)>,
    pub load_music: Vec<u8>,
    pub movies: Vec<Vec<u8>>,
    pub world_time: (u32, u32),
    pub time_of_day: (u32, u32, u32, u32),
    pub module_date: (u32, u32, u32, u32),
    pub start_waypoint: Vec<u8>,
    pub status: [u32; 10],
}

/// A host answering from `Facts`, recording every step and the savenfo.res written: the tests'
/// expectation and the runtime shadow's prediction.
#[derive(Debug, Default)]
pub struct Steps {
    pub facts: Facts,
    pub steps: Vec<Step>,
    pub info: Vec<Field>,
}

impl Steps {
    pub fn new(facts: Facts) -> Steps {
        Steps { facts, steps: Vec::new(), info: Vec::new() }
    }

    /// The server's steps alone (the client's calls left out).
    pub fn server_steps(&self) -> Vec<&Step> {
        self.steps.iter().filter(|s| !matches!(s, Step::Client(_) | Step::Timer)).collect()
    }
}

impl InfoValues for Steps {
    fn area_name(&mut self) -> Vec<u8> {
        self.facts.area_name.clone()
    }
    fn played_seconds(&mut self) -> u32 {
        self.facts.played
    }
    fn cheat_flags(&mut self) -> u8 {
        self.facts.cheat
    }
    fn save_name(&mut self) -> Vec<u8> {
        self.facts.save_name.clone()
    }
    fn timestamp(&mut self) -> u64 {
        self.facts.timestamp
    }
    fn pc_name(&mut self) -> Vec<u8> {
        self.facts.pc_name.clone()
    }
    fn save_number(&mut self) -> u32 {
        self.facts.number
    }
    fn gameplay_hint(&mut self) -> u8 {
        self.facts.gameplay_hint
    }
    fn story_hint(&mut self, i: u32) -> u8 {
        self.facts.story_hints.get(i as usize).copied().unwrap_or(0)
    }
    fn live_content(&mut self, slot: i32) -> Vec<u8> {
        self.facts.live.iter().find(|(s, _)| *s == slot).map(|(_, n)| n.clone()).unwrap_or_default()
    }
    fn alias_path(&mut self, alias: &str) -> String {
        self.facts.aliases.iter().find(|(a, _)| a.eq_ignore_ascii_case(alias)).map(|(_, p)| p.clone()).unwrap_or_default()
    }
    fn portraits(&mut self) -> Vec<Option<Vec<u8>>> {
        self.facts.portraits.clone()
    }
}

impl SaveSteps for Steps {
    fn client(&mut self, call: Client) {
        self.steps.push(Step::Client(call));
    }
    fn timer(&mut self) {
        self.steps.push(Step::Timer);
    }
    fn stall_event(&mut self, flag: u8) {
        self.steps.push(Step::Stall(flag));
    }
    fn end_stall_event(&mut self) {
        self.steps.push(Step::EndStall);
    }
    fn sound_mode(&mut self, mode: u32) {
        self.steps.push(Step::Sound(mode));
    }
    fn module_resource_name(&mut self) -> String {
        self.facts.module.clone()
    }
    fn save_state(&mut self) -> (String, String) {
        (self.facts.folder.clone(), self.facts.archive.clone())
    }
    fn save_module_state(&mut self) {
        self.steps.push(Step::ModuleState);
    }
    fn save_party(&mut self, folder: &str, update: bool) {
        self.steps.push(Step::Party(folder.into(), update));
    }
    fn save_globals(&mut self, folder: &str) {
        self.steps.push(Step::Globals(folder.into()));
    }
    fn player_file_flag(&mut self) -> bool {
        self.facts.player_file
    }
    fn save_player_file(&mut self, folder: &str) {
        self.steps.push(Step::PlayerFile(folder.into()));
    }
    fn write_info(&mut self, path: &str, restype: u16, fields: &[Field]) {
        self.steps.push(Step::Info(path.into(), restype));
        self.info = fields.to_vec();
    }
    fn create_archive(&mut self, path: &str) {
        self.steps.push(Step::Archive(path.into()));
    }
    fn import_files(&mut self, folder: &str, bar: (i32, i32)) {
        self.steps.push(Step::Import(folder.into(), bar));
    }
    fn finish_archive(&mut self, path: &str, read_back: bool) {
        self.steps.push(Step::Finish(path.into(), read_back));
    }
    fn save_state_done(&mut self) -> bool {
        self.facts.state_done
    }
    fn end_save_state(&mut self) {
        self.steps.push(Step::EndState);
    }
}

impl Autosave for Steps {
    fn create_directory(&mut self, alias: &str) -> bool {
        let made = self.facts.creatable.iter().any(|c| c.eq_ignore_ascii_case(alias));
        self.steps.push(Step::Created(alias.into(), made));
        made
    }
    fn clean_directory(&mut self, folder: &str) {
        self.steps.push(Step::Cleaned(folder.into()));
    }
    fn load_step(&mut self) -> u8 {
        self.facts.load_step
    }
    fn save_party_table(&mut self, folder: &str) {
        self.steps.push(Step::PartyTable(folder.into()));
    }
    fn talk(&mut self, strref: i32) -> Vec<u8> {
        self.facts.talk.iter().find(|(s, _)| *s == strref).map(|(_, t)| t.clone()).unwrap_or_default()
    }
    fn load_screens(&mut self) -> Option<&dyn Table> {
        self.facts.load_screens.as_ref().map(|t| t as &dyn Table)
    }
    fn exists(&mut self, resref: &str, restype: u16) -> bool {
        let resref: String = resref.chars().take(16).collect();
        self.facts.resources.iter().any(|(r, t)| *t == restype && r.eq_ignore_ascii_case(&resref))
    }
    fn load_music(&mut self, _module: &str) -> Vec<u8> {
        self.facts.load_music.clone()
    }
    fn move_movies(&mut self) -> Vec<Vec<u8>> {
        self.facts.movies.clone()
    }
    fn world_time(&mut self) -> (u32, u32) {
        self.facts.world_time
    }
    fn time_of_day(&mut self, _time: u32) -> (u32, u32, u32, u32) {
        self.facts.time_of_day
    }
    fn module_date(&mut self) -> (u32, u32, u32, u32) {
        self.facts.module_date
    }
    fn start_waypoint(&mut self) -> Vec<u8> {
        self.facts.start_waypoint.clone()
    }
    fn status_summary(&mut self) -> [u32; 10] {
        self.facts.status
    }
    fn copy_file(&mut self, from: &str, to: &str, restype: u16) {
        self.steps.push(Step::Copy(from.into(), to.into(), restype));
    }
}

/// A recorder for the module's savers: every call, in order (the tests' expectation).
#[derive(Clone, Debug, Default)]
pub struct Calls {
    /// CreateGFFFile's answer.
    pub creates: u32,
    pub calls: Vec<String>,
    /// resource manager: (name, held, made, demanded).
    pub resources: Vec<(String, bool, bool, bool)>,
    pub names: Option<Vec<String>>,
    pub limbo: Vec<(u32, bool)>,
}

impl ModuleIfo for Calls {
    fn save_player_list(&mut self, folder: &str) {
        self.calls.push(format!("SavePlayerList({folder})"));
    }
    fn add_to_archive(&mut self, name: &str, restype: u16, keep: u32) {
        self.calls.push(format!("AddResourceToERF({name}, {restype:#x}, {keep})"));
    }
    fn free_gff(&mut self) {
        self.calls.push("free".into());
    }
}

impl GffFile for Calls {
    fn create(&mut self, file_type: &str) -> u32 {
        self.calls.push(format!("CreateGFFFile({file_type}, V2.0)"));
        self.creates
    }
    fn add_list(&mut self, label: &str, then: Filler) {
        self.calls.push(format!("AddList({label}) {then:?}"));
    }
    fn write_field(&mut self, field: &Field) {
        self.calls.push(field.to_string());
    }
    fn save_creature(&mut self) {
        self.calls.push("SaveCreature".into());
    }
    fn write_file(&mut self, name: &str, restype: u16) {
        self.calls.push(format!("WriteGFFFile({name}, {restype:#x})"));
    }
    fn free(&mut self) {
        self.calls.push("free".into());
    }
}

impl AreaFiles for Calls {
    fn names(&mut self, restype: u16) -> Option<Vec<String>> {
        self.calls.push(format!("GetResList({restype:#x})"));
        self.names.clone()
    }
    fn held(&mut self, name: &str, _restype: u16) -> bool {
        self.resources.iter().find(|r| r.0.eq_ignore_ascii_case(name)).is_some_and(|r| r.1)
    }
    fn make(&mut self, name: &str, restype: u16, keep: u32) -> bool {
        self.calls.push(format!("new {} {name}.{restype}", if keep != 0 { "CResGFF" } else { "CRes" }));
        self.resources.iter().find(|r| r.0.eq_ignore_ascii_case(name)).is_none_or(|r| r.2)
    }
    fn demand(&mut self, name: &str, _restype: u16) -> bool {
        self.calls.push(format!("Demand({name})"));
        self.resources.iter().find(|r| r.0.eq_ignore_ascii_case(name)).is_some_and(|r| r.3)
    }
    fn add_to_archive(&mut self, name: &str, restype: u16, keep: u32) {
        self.calls.push(format!("AddResourceToERF({name}, {restype:#x}, {keep})"));
    }
    fn release(&mut self, name: &str, _restype: u16, made: bool) {
        self.calls.push(format!("ReleaseResObject({name}){}", if made { "; deleted" } else { "" }));
    }
}

impl Limbo for Calls {
    fn limbo_ids(&mut self) -> Vec<u32> {
        self.limbo.iter().map(|l| l.0).collect()
    }
    fn found(&mut self, id: u32) -> bool {
        self.limbo.iter().find(|l| l.0 == id).is_some_and(|l| l.1)
    }
    fn save_element(&mut self, id: u32) {
        self.calls.push(format!("element 4: ObjectId {id:#x}; SaveCreature"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_recorder_preserves_arguments() {
        let mut c = Calls {
            names: Some(vec!["201tel".into()]),
            resources: vec![("201tel".into(), false, true, true)],
            ..Calls::default()
        };
        ModuleIfo::save_player_list(&mut c, "GAMEINPROGRESS:");
        ModuleIfo::add_to_archive(&mut c, "module", 2014, 1);
        let _ = AreaFiles::names(&mut c, 2023);
        AreaFiles::add_to_archive(&mut c, "201tel", 2023, 0);
        assert_eq!(
            c.calls,
            [
                "SavePlayerList(GAMEINPROGRESS:)",
                "AddResourceToERF(module, 0x7de, 1)",
                "GetResList(0x7e7)",
                "AddResourceToERF(201tel, 0x7e7, 0)",
            ]
        );
    }
}
