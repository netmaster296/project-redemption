//! Saved games. Each save is a folder (`000018 - Game17`) holding:
//! - savenfo.res: what the load screen shows (save name, area, PC name, time played, portraits);
//! - GLOBALVARS.res: the global script variables, which hold the story's state ([`globals`]);
//! - PARTYTABLE.res: the party, credits, influence, journal and message logs ([`party`]);
//! - SAVEGAME.sav: an ERF with the state of every module visited, the PC, the NPCs who have
//! joined, the party's inventory and the faction standings ([`SaveGame`]);
//! - Screen.tga, the load-screen picture; autosaves have pifo.ifo (the PC) in its place.
//!
//! The game writes these one after another, so an interrupted save, or a slot a tool has
//! half cleared, can lack some; a missing file is None here rather than an error.

pub mod globals;
pub mod party;

use std::fs;
use std::path::{Path, PathBuf};

use crate::archive::Archive;
use crate::erf::Erf;
use crate::gff::{Gff, LocString, Struct, Value};
use crate::{Error, ResRef, ResType, Result, bad};

pub use globals::{Globals, Location};
pub use party::PartyTable;

pub const INFO_FILE: &str = "savenfo.res";
pub const GLOBALS_FILE: &str = "GLOBALVARS.res";
pub const PARTY_FILE: &str = "PARTYTABLE.res";
pub const GAME_FILE: &str = "SAVEGAME.sav";

/// A save folder, with each of its files parsed if it's there.
pub struct Save {
    pub dir: PathBuf,
    pub info: Option<SaveInfo>,
    pub globals: Option<Globals>,
    pub party: Option<PartyTable>,
    pub game: Option<SaveGame>,
}

impl Save {
    /// Reads the folder. A file that is there but doesn't parse is an error naming the file;
    /// a folder with none of the four files isn't a save.
    pub fn open(dir: impl AsRef<Path>) -> Result<Save> {
        let dir = dir.as_ref().to_path_buf();
        if !dir.is_dir() {
            return Err(bad(format!("{}: no such folder", dir.display())));
        }
        let info = load(&dir, INFO_FILE, |path| SaveInfo::parse(&fs::read(path)?))?;
        let globals = load(&dir, GLOBALS_FILE, |path| Globals::parse(&fs::read(path)?))?;
        let party = load(&dir, PARTY_FILE, |path| PartyTable::parse(&fs::read(path)?))?;
        let game = load(&dir, GAME_FILE, SaveGame::open)?;
        if info.is_none() && globals.is_none() && party.is_none() && game.is_none() {
            return Err(bad(format!("{}: not a saved game (no {INFO_FILE}, {GLOBALS_FILE}, {PARTY_FILE} or {GAME_FILE})", dir.display())));
        }
        Ok(Save { dir, info, globals, party, game })
    }

    /// The save's files that aren't in the folder.
    pub fn missing(&self) -> Vec<&'static str> {
        let present = [self.info.is_some(), self.globals.is_some(), self.party.is_some(), self.game.is_some()];
        [INFO_FILE, GLOBALS_FILE, PARTY_FILE, GAME_FILE].into_iter().zip(present).filter(|(_, p)| !p).map(|(name, _)| name).collect()
    }

    /// The saved state of the module the player was in (savenfo.res names it), if SAVEGAME.sav
    /// has it. Autosaves are written on the way into a module, before it has a state to save.
    pub fn current_module(&self) -> Result<Option<ModuleState>> {
        let (Some(info), Some(game)) = (&self.info, &self.game) else { return Ok(None) };
        game.module(&info.last_module)
    }
}

/// savenfo.res ("NFO "): the save's entry on the load screen.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveInfo {
    /// What the player typed when saving; autosaves have none.
    pub save_name: Option<String>,
    /// Normally the number in the folder's name ("000018 - Game17" is 18); the autosave's is 0.
    pub save_number: i64,
    pub pc_name: String,
    pub area_name: String,
    /// The module the player was in, as the game spells it (sometimes upper case).
    pub last_module: String,
    pub seconds_played: i64,
    /// The computer's local clock time when the game was saved, as a Windows FILETIME
    /// (100 ns ticks since 1601).
    pub timestamp: i64,
    /// Nonzero after cheats have been used.
    pub cheat_used: i64,
    /// The hints the load screen shows: GAMEPLAYHINT and STORYHINT0-9.
    pub gameplay_hint: i64,
    pub story_hints: Vec<i64>,
    /// The party's portraits, PC first.
    pub portraits: Vec<ResRef>,
    /// Legacy header content fields (unused on PC).
    pub live: Vec<String>,
    pub live_content: Option<i64>,
    /// Autosaves only: PCAUTOSAVE, the load screen picture to show instead of Screen.tga, and
    /// the parameters of the area transition the autosave was made on.
    pub autosave: bool,
    pub screenshot: Option<String>,
    pub autosave_params: Option<Struct>,
}

impl SaveInfo {
    pub fn parse(data: &[u8]) -> Result<SaveInfo> {
        SaveInfo::from_gff(&Gff::parse(data)?)
    }

    pub fn from_gff(gff: &Gff) -> Result<SaveInfo> {
        let s = &gff.root;
        let portraits = (0..3)
            .filter_map(|i| match s.get(&format!("PORTRAIT{i}")) {
                Some(Value::ResRef(r)) => Some(r.clone()),
                _ => None,
            })
            .collect();
        Ok(SaveInfo {
            save_name: optional_string(s, "SAVEGAMENAME")?,
            save_number: int(s, "SAVENUMBER")?,
            pc_name: string(s, "PCNAME")?,
            area_name: string(s, "AREANAME")?,
            last_module: string(s, "LASTMODULE")?,
            seconds_played: int(s, "TIMEPLAYED")?,
            timestamp: int(s, "TIMESTAMP")?,
            cheat_used: int(s, "CHEATUSED")?,
            gameplay_hint: int(s, "GAMEPLAYHINT")?,
            story_hints: (0..10).map(|i| optional_int(s, &format!("STORYHINT{i}"))).filter_map(Result::transpose).collect::<Result<_>>()?,
            portraits,
            live: (1..=6).map(|i| optional_string(s, &format!("LIVE{i}"))).filter_map(Result::transpose).collect::<Result<_>>()?,
            live_content: optional_int(s, "LIVECONTENT")?,
            autosave: optional_int(s, "PCAUTOSAVE")?.is_some_and(|v| v != 0),
            screenshot: optional_string(s, "SCREENSHOT")?,
            autosave_params: match s.get("AUTOSAVEPARAMS") {
                Some(Value::Struct(params)) => Some((**params).clone()),
                _ => None,
            },
        })
    }
}

/// SAVEGAME.sav: an ERF of everything that has a state of its own. Read on demand; the file
/// is tens of megabytes.
/// - `<module>.sav`, one per module visited: a nested ERF with the module's module.ifo and its
/// area's .git and .are as they were when the player last left (see [`ModuleState`]);
/// - pc.utc, the player character;
/// - availnpcN.utc, each NPC who has been in the party (N is the NPC_* number, see
/// [`party::NPC_NAMES`]), and availpupN.utc for puppets (Bao-Dur's remote);
/// - inventory.res, the party's shared inventory;
/// - repute.fac, how the factions stand towards each other.
pub struct SaveGame {
    pub archive: Archive,
}

impl SaveGame {
    pub fn open(path: &Path) -> Result<SaveGame> {
        Ok(SaveGame { archive: Archive::open(path)? })
    }

    /// The modules that have a saved state, in archive order.
    pub fn module_names(&self) -> Vec<&ResRef> {
        self.archive.entries.iter().filter(|e| e.restype == SAV).map(|e| &e.resref).collect()
    }

    /// A module's saved state, or None if the player hasn't left it yet (or never went there).
    pub fn module(&self, name: &str) -> Result<Option<ModuleState>> {
        let Some(entry) = self.archive.find(name, SAV) else { return Ok(None) };
        let erf = Erf::parse(self.archive.read(entry)?).map_err(|e| in_file(&entry.file_name(), e))?;
        Ok(Some(ModuleState { name: entry.resref.clone(), erf }))
    }

    /// One of the GFF resources at the top level, such as pc.utc or inventory.res.
    pub fn gff(&self, name: &str, restype: ResType) -> Result<Option<Gff>> {
        let Some(entry) = self.archive.find(name, restype) else { return Ok(None) };
        let data = self.archive.read(entry)?;
        Gff::parse(&data).map(Some).map_err(|e| in_file(&entry.file_name(), e))
    }
}

const SAV: ResType = ResType(2057);
const IFO: ResType = ResType(2014);
const GIT: ResType = ResType(2023);

/// One module's saved state, a .sav inside SAVEGAME.sav.
pub struct ModuleState {
    pub name: ResRef,
    pub erf: Erf,
}

impl ModuleState {
    /// module.ifo: the module's clock and scripts, and the player (Mod_PlayerList).
    pub fn ifo(&self) -> Result<Option<Gff>> {
        self.gff(self.erf.find("module", IFO))
    }

    /// The area's .git: every object in it, with its current state. KOTOR II modules have one
    /// area each.
    pub fn git(&self) -> Result<Option<Gff>> {
        self.gff(self.erf.entries.iter().find(|e| e.restype == GIT))
    }

    /// The objects in the area, list by list.
    pub fn objects(&self) -> Result<Vec<GitObject>> {
        Ok(self.git()?.map(|git| git_objects(&git)).unwrap_or_default())
    }

    /// The creature the player controlled when this state was saved: in the module the save
    /// was made in, where the player is now; in the others, where they left. Usually the PC,
    /// unless the story had handed control to an NPC (Mira, for her part of Nar Shaddaa).
    pub fn player(&self) -> Result<Option<GitObject>> {
        let Some(ifo) = self.ifo()? else { return Ok(None) };
        let player = match ifo.root.get("Mod_PlayerList") {
            Some(Value::List(players)) => players.first().map(|p| git_object(ObjectKind::Creature, p)),
            _ => None,
        };
        Ok(player)
    }

    fn gff(&self, entry: Option<&crate::Entry>) -> Result<Option<Gff>> {
        let Some(entry) = entry else { return Ok(None) };
        let gff = Gff::parse(self.erf.read(entry)?);
        gff.map(Some).map_err(|e| in_file(&format!("{}.sav/{}", self.name, entry.file_name()), e))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectKind {
    Creature,
    Placeable,
    Door,
    Trigger,
    Waypoint,
    Sound,
    Store,
    Encounter,
    AreaEffect,
    Camera,
}

/// The .git lists, in the order the game writes them.
pub const GIT_LISTS: [(&str, ObjectKind); 10] = [
    ("Creature List", ObjectKind::Creature),
    ("Door List", ObjectKind::Door),
    ("TriggerList", ObjectKind::Trigger),
    ("Encounter List", ObjectKind::Encounter),
    ("WaypointList", ObjectKind::Waypoint),
    ("SoundList", ObjectKind::Sound),
    ("Placeable List", ObjectKind::Placeable),
    ("StoreList", ObjectKind::Store),
    ("AreaEffectList", ObjectKind::AreaEffect),
    ("CameraList", ObjectKind::Camera),
];

/// An object in an area, with what identifies it and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct GitObject {
    pub kind: ObjectKind,
    /// The object id it had in the running game, which saved .git files record.
    pub object_id: Option<i64>,
    pub tag: String,
    pub name: Option<LocString>,
    pub position: Option<[f32; 3]>,
}

/// Every object in a .git. Fields an object lacks are left empty rather than treated as
/// errors: each list spells its fields differently, and this is for looking, not loading.
pub fn git_objects(git: &Gff) -> Vec<GitObject> {
    let mut objects = Vec::new();
    for (label, kind) in GIT_LISTS {
        if let Some(Value::List(items)) = git.root.get(label) {
            objects.extend(items.iter().map(|s| git_object(kind, s)));
        }
    }
    objects
}

fn git_object(kind: ObjectKind, s: &Struct) -> GitObject {
    let float = |label: &str| match s.get(label) {
        Some(Value::Float(v)) => Some(*v),
        _ => None,
    };
    let triple = |x: &str, y: &str, z: &str| Some([float(x)?, float(y)?, float(z)?]);
    let position = triple("XPosition", "YPosition", "ZPosition").or_else(|| triple("X", "Y", "Z")).or_else(|| match s.get("Position") {
        Some(Value::Vector(v)) => Some(*v),
        _ => None,
    });
    // Creatures have FirstName, placeables, doors and stores LocName, the rest LocalizedName.
    let name = ["FirstName", "LocName", "LocalizedName"].into_iter().find_map(|label| match s.get(label) {
        Some(Value::LocString(name)) => Some(name.clone()),
        _ => None,
    });
    let tag = match s.get("Tag") {
        Some(Value::String(tag)) => tag.clone(),
        _ => String::new(),
    };
    GitObject { kind, object_id: s.get("ObjectId").and_then(Value::as_int), tag, name, position }
}

/// Changes to make in a copy of a save.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edits {
    /// Global numbers to set, by name (case doesn't matter, as in the game).
    pub numbers: Vec<(String, i8)>,
    pub booleans: Vec<(String, bool)>,
    /// The name the load screen shows (SAVEGAMENAME in savenfo.res).
    pub save_name: Option<String>,
}

/// One file of a copy made by [`copy_with_edits`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopiedFile {
    pub name: String,
    /// Re-encoded with the GFF writer because an edit applied to it; otherwise copied as is.
    pub rewritten: bool,
}

/// Copies the save in `from` to the folder `to` with `edits` applied; `from` is only read.
/// Files no edit applies to are copied byte for byte. Edited GFFs are re-encoded with the GFF
/// writer, which keeps every value (`tsl save verify` checks it on real saves) but lays some
/// files out in a different order than the game's save code does (GLOBALVARS.res is one);
/// the game reads either. Everything is checked before anything is written: an edit naming a
/// variable the save doesn't have fails with nothing written.
///
/// `to` must be new or empty, so a copy can't overwrite another save.
pub fn copy_with_edits(from: &Path, to: &Path, edits: &Edits) -> Result<Vec<CopiedFile>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        // A save folder has no subfolders; anything else isn't part of the save.
        if entry.file_type()?.is_file() {
            files.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    files.sort();

    let edits_globals = !edits.numbers.is_empty() || !edits.booleans.is_empty();
    let mut contents = Vec::new();
    for name in &files {
        let data = fs::read(from.join(name))?;
        let edited = if edits_globals && name.eq_ignore_ascii_case(GLOBALS_FILE) {
            Some(edit_globals(&data, edits).map_err(|e| in_file(name, e))?)
        } else if let (Some(save_name), true) = (&edits.save_name, name.eq_ignore_ascii_case(INFO_FILE)) {
            let mut gff = Gff::parse(&data).map_err(|e| in_file(name, e))?;
            gff.root.set("SAVEGAMENAME", Value::String(save_name.clone()));
            Some(gff.write())
        } else {
            None
        };
        let rewritten = edited.is_some();
        contents.push((CopiedFile { name: name.clone(), rewritten }, edited.unwrap_or(data)));
    }
    let has = |file: &str| files.iter().any(|name| name.eq_ignore_ascii_case(file));
    if edits_globals && !has(GLOBALS_FILE) {
        return Err(bad(format!("{}: no {GLOBALS_FILE} to set globals in", from.display())));
    }
    if edits.save_name.is_some() && !has(INFO_FILE) {
        return Err(bad(format!("{}: no {INFO_FILE} to name the save in", from.display())));
    }

    if to.exists() && fs::read_dir(to)?.next().is_some() {
        return Err(bad(format!("{}: already exists and isn't empty", to.display())));
    }
    if resolve(to)?.starts_with(fs::canonicalize(from)?) {
        return Err(bad(format!("{}: the copy can't go inside the save it's copied from", to.display())));
    }
    fs::create_dir_all(to)?;
    for (file, data) in &contents {
        fs::write(to.join(&file.name), data)?;
    }
    Ok(contents.into_iter().map(|(file, _)| file).collect())
}

fn edit_globals(data: &[u8], edits: &Edits) -> Result<Vec<u8>> {
    let mut gff = Gff::parse(data)?;
    let mut globals = Globals::from_gff(&gff)?;
    for (name, value) in &edits.numbers {
        globals.set_number(name, *value)?;
    }
    for (name, value) in &edits.booleans {
        globals.set_boolean(name, *value)?;
    }
    globals.store(&mut gff)?;
    Ok(gff.write())
}

/// `path` made absolute, with the part that exists resolved as `fs::canonicalize` would, so a
/// folder that doesn't exist yet can be compared with one that does.
fn resolve(path: &Path) -> Result<PathBuf> {
    let mut existing = path;
    let mut rest = Vec::new();
    while !existing.as_os_str().is_empty() && !existing.exists() {
        let (Some(parent), Some(name)) = (existing.parent(), existing.file_name()) else { break };
        rest.push(name);
        existing = parent;
    }
    let base = if existing.as_os_str().is_empty() { std::env::current_dir()? } else { fs::canonicalize(existing)? };
    Ok(rest.iter().rev().fold(base, |path, name| path.join(name)))
}

/// The file in `dir` called `name`, whatever its case: the game writes savenfo.res in lower
/// case and the others in upper, and copies made by other tools vary.
pub fn find_file(dir: &Path, name: &str) -> Result<Option<PathBuf>> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(name)) && entry.file_type()?.is_file() {
            return Ok(Some(entry.path()));
        }
    }
    Ok(None)
}

fn load<T>(dir: &Path, name: &str, parse: impl FnOnce(&Path) -> Result<T>) -> Result<Option<T>> {
    let Some(path) = find_file(dir, name)? else { return Ok(None) };
    parse(&path).map(Some).map_err(|e| in_file(name, e))
}

/// Puts the name of the file an error came from in front of it.
fn in_file(name: &str, e: Error) -> Error {
    match e {
        Error::Io(e) => Error::Io(std::io::Error::new(e.kind(), format!("{name}: {e}"))),
        Error::Format(msg) => Error::Format(format!("{name}: {msg}")),
    }
}

// Field readers for the save's GFFs, whose fields are fixed: a missing field or one of the
// wrong type means the file isn't what we think it is.

fn field<'a>(s: &'a Struct, label: &str) -> Result<&'a Value> {
    s.get(label).ok_or_else(|| bad(format!("no {label} field")))
}

fn int(s: &Struct, label: &str) -> Result<i64> {
    field(s, label)?.as_int().ok_or_else(|| bad(format!("{label} is not an integer")))
}

fn optional_int(s: &Struct, label: &str) -> Result<Option<i64>> {
    s.get(label).map(|_| int(s, label)).transpose()
}

fn float(s: &Struct, label: &str) -> Result<f32> {
    match field(s, label)? {
        Value::Float(v) => Ok(*v),
        _ => Err(bad(format!("{label} is not a float"))),
    }
}

fn string(s: &Struct, label: &str) -> Result<String> {
    match field(s, label)? {
        Value::String(v) => Ok(v.clone()),
        _ => Err(bad(format!("{label} is not a string"))),
    }
}

fn optional_string(s: &Struct, label: &str) -> Result<Option<String>> {
    s.get(label).map(|_| string(s, label)).transpose()
}

fn list<'a>(s: &'a Struct, label: &str) -> Result<&'a [Struct]> {
    match field(s, label)? {
        Value::List(items) => Ok(items),
        _ => Err(bad(format!("{label} is not a list"))),
    }
}

fn void<'a>(s: &'a Struct, label: &str) -> Result<&'a [u8]> {
    match field(s, label)? {
        Value::Void(bytes) => Ok(bytes),
        _ => Err(bad(format!("{label} is not a binary field"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff::Field;

    fn field(label: &str, value: Value) -> Field {
        Field { label: label.into(), value }
    }

    fn gff(file_type: &str, fields: Vec<Field>) -> Gff {
        Gff { file_type: file_type.into(), root: Struct { id: u32::MAX, fields } }
    }

    fn names(names: &[&str]) -> Value {
        Value::List(names.iter().map(|n| Struct { id: 0, fields: vec![field("Name", Value::String(n.to_string()))] }).collect())
    }

    /// A save folder with a small GLOBALVARS.res and savenfo.res and two files that aren't
    /// GFFs, under a fresh temporary folder.
    fn sample_save(test: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("tsl-save-test-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let save = root.join("000005 - Game4");
        fs::create_dir_all(&save).unwrap();
        let globals = gff(
            "GVT ",
            vec![
                field("CatBoolean", names(&["B_DONE", "B_OTHER"])),
                field("CatNumber", names(&["N_STAGE"])),
                field("CatLocation", names(&[])),
                field("CatString", names(&[])),
                field("ValBoolean", Value::Void(vec![0b0100_0000])),
                field("ValNumber", Value::Void(vec![3])),
                field("ValLocation", Value::Void(vec![0; 2400])),
                field("ValString", Value::List(Vec::new())),
            ],
        );
        fs::write(save.join(GLOBALS_FILE), globals.write()).unwrap();
        let info = gff(
            "NFO ",
            vec![
                field("AREANAME", Value::String("Dev Room".into())),
                field("LASTMODULE", Value::String("devroom".into())),
                field("TIMEPLAYED", Value::Dword(872281)),
                field("CHEATUSED", Value::Byte(0)),
                field("SAVEGAMENAME", Value::String("before".into())),
                field("TIMESTAMP", Value::Dword64(134_361_852_528_540_000)),
                field("PCNAME", Value::String("Meetra Surik".into())),
                field("SAVENUMBER", Value::Dword(5)),
                field("GAMEPLAYHINT", Value::Byte(29)),
                field("PORTRAIT0", Value::ResRef(ResRef::new("po_pfhc06"))),
            ],
        );
        fs::write(save.join(INFO_FILE), info.write()).unwrap();
        fs::write(save.join("Screen.tga"), [1, 2, 3]).unwrap();
        fs::write(save.join(GAME_FILE), crate::erf::write(b"MOD ", &[])).unwrap();
        (root, save)
    }

    #[test]
    fn copies_unedited_files_byte_for_byte() {
        let (root, save) = sample_save("plain");
        let copy = root.join("copy");
        let files = copy_with_edits(&save, &copy, &Edits::default()).unwrap();
        assert_eq!(files.len(), 4);
        for file in files {
            assert!(!file.rewritten);
            assert_eq!(fs::read(copy.join(&file.name)).unwrap(), fs::read(save.join(&file.name)).unwrap(), "{}", file.name);
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn edits_rewrite_only_the_files_they_touch() {
        let (root, save) = sample_save("edits");
        let copy = root.join("copy");
        let edits = Edits {
            numbers: vec![("n_stage".into(), -7)],
            booleans: vec![("B_DONE".into(), true), ("B_OTHER".into(), false)],
            save_name: Some("after".into()),
        };
        let files = copy_with_edits(&save, &copy, &edits).unwrap();
        let rewritten: Vec<&str> = files.iter().filter(|f| f.rewritten).map(|f| f.name.as_str()).collect();
        assert_eq!(rewritten, [GLOBALS_FILE, INFO_FILE]);
        let globals = Globals::parse(&fs::read(copy.join(GLOBALS_FILE)).unwrap()).unwrap();
        assert_eq!(globals.number("N_STAGE"), Some(-7));
        assert_eq!(globals.booleans, [("B_DONE".to_string(), true), ("B_OTHER".to_string(), false)]);
        let info = Gff::parse(&fs::read(copy.join(INFO_FILE)).unwrap()).unwrap();
        assert_eq!(info.root.get("SAVEGAMENAME"), Some(&Value::String("after".into())));
        assert_eq!(info.root.get("AREANAME"), Some(&Value::String("Dev Room".into())));
        assert_eq!(fs::read(copy.join("Screen.tga")).unwrap(), [1, 2, 3]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn refuses_bad_edits_and_destinations_without_writing() {
        let (root, save) = sample_save("refuse");
        let unknown = Edits { numbers: vec![("NOT_A_GLOBAL".into(), 1)], ..Edits::default() };
        assert!(copy_with_edits(&save, &root.join("a"), &unknown).is_err());
        assert!(!root.join("a").exists());
        // Into the save itself, into a folder inside it, or over another save.
        assert!(copy_with_edits(&save, &save, &Edits::default()).is_err());
        assert!(copy_with_edits(&save, &save.join("inner"), &Edits::default()).is_err());
        assert!(!save.join("inner").exists());
        let other = root.join("other");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join(INFO_FILE), b"x").unwrap();
        assert!(copy_with_edits(&save, &other, &Edits::default()).is_err());
        assert_eq!(fs::read(other.join(INFO_FILE)).unwrap(), b"x");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn open_tolerates_missing_files_but_not_an_empty_folder() {
        let (root, save) = sample_save("open");
        let opened = Save::open(&save).unwrap();
        assert_eq!(opened.missing(), [PARTY_FILE]);
        let info = opened.info.as_ref().unwrap();
        assert_eq!((info.save_name.as_deref(), info.pc_name.as_str(), info.save_number), (Some("before"), "Meetra Surik", 5));
        assert_eq!((info.story_hints.len(), info.portraits.len(), info.autosave), (0, 1, false));
        // The current module's state isn't in this (empty) SAVEGAME.sav.
        assert!(opened.current_module().unwrap().is_none());

        // A file that's there but broken is an error that names it.
        fs::write(save.join(PARTY_FILE), b"PT  V3.2 truncated").unwrap();
        let error = Save::open(&save).err().unwrap().to_string();
        assert!(error.starts_with(PARTY_FILE), "{error}");

        let empty = root.join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert!(Save::open(&empty).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn git_objects_find_positions_in_each_lists_spelling() {
        let creature = Struct {
            id: 4,
            fields: vec![
                field("ObjectId", Value::Dword(2)),
                field("Tag", Value::String("dev_a_trooper1".into())),
                field("FirstName", Value::LocString(LocString { strref: Some(5549), strings: vec![(0, "Sith Trooper".into())] })),
                field("XPosition", Value::Float(-3.0)),
                field("YPosition", Value::Float(1.5)),
                field("ZPosition", Value::Float(-0.25)),
            ],
        };
        let placeable = Struct {
            id: 9,
            fields: vec![
                field("Tag", Value::String("box".into())),
                field("X", Value::Float(1.0)),
                field("Y", Value::Float(2.0)),
                field("Z", Value::Float(3.0)),
            ],
        };
        let lists = vec![field("Creature List", Value::List(vec![creature])), field("Placeable List", Value::List(vec![placeable]))];
        let git = gff("GIT ", lists);
        let objects = git_objects(&git);
        assert_eq!(objects.len(), 2);
        assert_eq!((objects[0].kind, objects[0].object_id, objects[0].tag.as_str()), (ObjectKind::Creature, Some(2), "dev_a_trooper1"));
        assert_eq!(objects[0].position, Some([-3.0, 1.5, -0.25]));
        assert_eq!(objects[0].name.as_ref().and_then(|n| n.strref), Some(5549));
        assert_eq!((objects[1].kind, objects[1].position), (ObjectKind::Placeable, Some([1.0, 2.0, 3.0])));
    }
}
