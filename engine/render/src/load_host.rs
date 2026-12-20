//! The host answers the callees the way the game's would, on folders: `SAVES:` is the saves folder the screens list
//! (`--saves`), read and never written; `GAMEINPROGRESS:`, `FUTUREGAME:` and `TEMP:` are folders under the session's
//! own temporary directory (never next to the player's saves). A directory call or a rename on any other folder is
//! refused and said. CERFFile's unpack writes the archive's resources into its folder, calling
//! (saveload_lifted.rs `load_progress`) after each as does; the autosave's parameters are read by the
//! standalone over the savenfo.res of the folder the load adds; the load screen's bar, the move-to waypoint
//! the time, the six movies, the load music, the module started and the slot loaded are kept in [`Decided`], and each
//! stage prints a `load:...` line. The module itself is then loaded as `--save SLOT --play` does (loadgame.rs): the
//! viewer has no in-place load (the third plan's question [cli-gui-anim] 1 waits on the user).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use tsl_formats::gff::{Gff, Struct, Value};
use tsl_net::client::world_host::{APP_MANAGER, Arg, WorldHost};
use tsl_render::load_flow::{self as l, callee as c, global as g};
use tsl_render::saveload_flow::params_callee as p;

/// The host's objects (its own addresses; the lifts only read and write them through the host).
const MANAGER: u32 = 0x2000_0000;
const CLIENT_APP: u32 = 0x2000_1000;
const SERVER_APP: u32 = 0x2000_2000;
const EXO_BASE: u32 = 0x2000_3000;
const ALIASES: u32 = 0x2000_4000;
const RESMAN: u32 = 0x2000_5000;
const TLK: u32 = 0x2000_6000;
const IN_GAME_GUI: u32 = 0x2000_7000;
const MESSAGE_BOX: u32 = 0x2000_8000;
const GUI_MANAGER: u32 = 0x2000_9000;
/// The save screen (CSWGuiSaveLoad) and the in-game GUI the quick load runs on.
pub const SCREEN: u32 = 0x2100_0000;
pub const GUI: u32 = 0x2200_0000;
/// The entry the screen's Load is given.
pub const ENTRY: u32 = 0x2300_0000;
/// Where operator new's blocks and the folder list's strings go.
const HEAP: u32 = 0x3000_0000;

/// What the standalone load decided: the slot to load, the autosave's module start and
/// its parameters, the bar's values.
#[derive(Clone, Debug, Default)]
pub struct Decided {
    /// LOAD_GAME(number, tail, module): the slot's folder under `SAVES:`.
    pub load: Option<PathBuf>,
    /// : the module an autosave starts.
    pub start_module: Option<String>,
    /// : the move-to waypoint ("" for the module's own start).
    pub waypoint: Option<String>,
    /// the six movies (the empty ones included).
    pub movies: Vec<String>,
    /// last music (the autosave's LOADMUSIC).
    pub music: Option<String>,
    /// year, month, day, hour, minute, second, millisecond.
    pub time: Option<[u32; 7]>,
    /// SetMoveToPausedTimeOfDay and SetMoveToPausedCalendarDay.
    pub paused_time: Option<u32>,
    pub paused_day: Option<u32>,
    /// values, in order.
    pub bar: Vec<u32>,
    /// GAMEINPROGRESS: holds the slot's game (the rename made, or the autosave unpacked).
    pub staged: bool,
}

pub struct LoadHost {
    mem: BTreeMap<u32, u8>,
    texts: BTreeMap<u32, Vec<u8>>,
    saves: PathBuf,
    staging: PathBuf,
    next_block: u32,
    erf: Option<PathBuf>,
    resource_dirs: Vec<PathBuf>,
    nfo: Option<Gff>,
    params_struct: Option<Struct>,
    pub decided: Decided,
    /// Each stage's line (also printed as it happens).
    pub lines: Vec<String>,
}

impl LoadHost {
    /// A host over the saves folder `saves`, staging under `staging` (made if missing).
    pub fn new(saves: &Path, staging: &Path) -> LoadHost {
        let mut h = LoadHost {
            mem: BTreeMap::new(),
            texts: BTreeMap::new(),
            saves: saves.to_path_buf(),
            staging: staging.to_path_buf(),
            next_block: HEAP,
            erf: None,
            resource_dirs: Vec::new(),
            nfo: None,
            params_struct: None,
            decided: Decided::default(),
            lines: Vec::new(),
        };
        h.poke(APP_MANAGER, MANAGER);
        h.poke(MANAGER + 4, CLIENT_APP);
        h.poke(MANAGER + 8, SERVER_APP);
        h.poke(g::EXO_BASE, EXO_BASE);
        h.poke(EXO_BASE + 0xc, ALIASES);
        h.poke(g::RESMAN, RESMAN);
        h.poke(g::TLK, TLK);
        h.poke(IN_GAME_GUI + 0xa0, MESSAGE_BOX);
        h.poke(SCREEN + 0x1c, GUI_MANAGER);
        h.poke(GUI + 0x38, GUI_MANAGER);
        h
    }

    fn poke(&mut self, at: u32, v: u32) {
        for (i, b) in v.to_le_bytes().into_iter().enumerate() {
            self.mem.insert(at.wrapping_add(i as u32), b);
        }
    }

    fn say(&mut self, line: String) {
        println!("{line}");
        self.lines.push(line);
    }

    /// An alias's folder: `SAVES:` the saves folder, the three staging aliases under the session's directory.
    fn folder_of(&self, alias: &[u8]) -> Option<(PathBuf, bool)> {
        let text = String::from_utf8_lossy(alias).into_owned();
        let (head, rest) = text.split_once(':')?;
        let rest = rest.trim_start_matches(['\\', '/']);
        let (base, writable) = match head.to_ascii_uppercase().as_str() {
            "SAVES" => (self.saves.clone(), false),
            "GAMEINPROGRESS" => (self.staging.join("gameinprogress"), true),
            "FUTUREGAME" => (self.staging.join("futuregame"), true),
            "TEMP" => (self.staging.join("temp"), true),
            _ => return None,
        };
        let mut path = base;
        for part in rest.split(['\\', '/']).filter(|p| !p.is_empty()) {
            path.push(part);
        }
        Some((path, writable))
    }

    /// A folder the host may write: one of the staging folders, or a path inside them.
    fn writable(&self, path: &Path) -> bool {
        path.starts_with(&self.staging)
    }

    fn new_block(&mut self, size: u32) -> u32 {
        let at = self.next_block;
        self.next_block = self.next_block.wrapping_add(size.max(0x10).next_multiple_of(0x100));
        at
    }

    fn text_of(args: &[Arg], i: usize) -> Vec<u8> {
        match args.get(i) {
            Some(Arg::Text(t)) => t.clone(),
            _ => Vec::new(),
        }
    }

    fn int_of(args: &[Arg], i: usize) -> u32 {
        match args.get(i) {
            Some(Arg::Int(v)) => *v,
            _ => 0,
        }
    }

    /// The folder list makes: the subfolders in the directory's order (NTFS: by name, without case).
    fn list_folders(&mut self, alias: &[u8]) {
        let mut names: Vec<String> = match self.folder_of(alias).map(|(p, _)| p) {
            Some(dir) => std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect(),
            None => Vec::new(),
        };
        names.sort_by_key(|n| n.to_ascii_uppercase());
        let data = self.new_block(8 * names.len() as u32);
        for (i, n) in names.iter().enumerate() {
            self.texts.insert(data + 8 * i as u32, n.as_bytes().to_vec());
        }
        self.write(l::LOCAL_LIST, data);
        self.write(l::LOCAL_LIST + 4, names.len() as u32);
    }

    /// LoadData into the entry `at` from the folder `name` of `SAVES:` (saveslots.rs `Slot::load`, the hint bytes
    /// from savenfo.res).
    fn load_data(&mut self, at: u32, name: &[u8]) {
        let dir = self.saves.join(String::from_utf8_lossy(name).as_ref());
        let slot = crate::saveslots::Slot::load(&dir);
        self.write(at + 0x1d0, slot.flags);
        self.write(at + 0x1d4, slot.number);
        self.set_text(at + 0x1f4, slot.tail.as_bytes());
        self.set_text(at + 0x204, slot.last_module.as_bytes());
        self.set_text(at + 0x1ec, slot.name.as_bytes());
        let nfo = std::fs::read(dir.join("savenfo.res")).ok().and_then(|d| Gff::parse(&d).ok());
        let byte = |label: &str| nfo.as_ref().and_then(|g| g.root.get(label)).and_then(|v| v.as_int()).unwrap_or(0) as u8;
        let hint = byte("GAMEPLAYHINT");
        self.write_byte(at + 0x1e0, hint);
        for i in 0..10u32 {
            let b = byte(&format!("STORYHINT{i}"));
            self.write_byte(at + 0x1e1 + i, b);
        }
    }

    /// : the archive's resources written into `to`, the progress callback after each and once at the end.
    fn unpack(&mut self, to: &[u8], base: u32, span: u32) {
        let Some(from) = self.erf.clone() else {
            self.say("load: no archive opened to unpack".into());
            return;
        };
        let Some((dest, true)) = self.folder_of(to).filter(|(d, w)| *w && self.writable(d)) else {
            self.say(format!("load: won't unpack into {}", String::from_utf8_lossy(to)));
            return;
        };
        let erf = match std::fs::read(&from).map_err(|e| e.to_string()).and_then(|d| tsl_formats::erf::Erf::parse(d).map_err(|e| e.to_string())) {
            Ok(e) => e,
            Err(e) => {
                self.say(format!("load: {}: {e}", from.display()));
                return;
            }
        };
        let _ = std::fs::create_dir_all(&dest);
        let n = erf.entries.len() as i32;
        let mut written = 0;
        for (i, entry) in erf.entries.iter().enumerate() {
            if let (Some(ext), Ok(bytes)) = (entry.restype.extension(), erf.read(entry))
                && std::fs::write(dest.join(format!("{}.{ext}", entry.resref.as_str())), bytes).is_ok()
            {
                written += 1;
            }
            tsl_render::saveload_flow::load_progress(self, i as i32, n, base as i32, span as i32);
        }
        tsl_render::saveload_flow::load_progress(self, n, n, base as i32, span as i32);
        self.say(format!("load: {} unpacked into {} ({written} of {n} resources)", from.display(), dest.display()));
    }

    fn params_field(&self, label: &[u8]) -> Option<&Value> {
        self.params_struct.as_ref()?.get(&String::from_utf8_lossy(label))
    }

    /// The callees, answered.
    fn answer(&mut self, f: u32, this: u32, args: &[Arg]) -> u32 {
        match f {
            c::IN_GAME_GUI => IN_GAME_GUI,
            c::NEW => {
                let size = Self::int_of(args, 0);
                self.new_block(size)
            }
            c::LIST_FOLDERS => {
                let alias = Self::text_of(args, 1);
                self.list_folders(&alias);
                0
            }
            c::FILTER_FOLDERS => 0,
            c::LOAD_DATA => {
                let name = Self::text_of(args, 0);
                self.load_data(this, &name);
                0
            }
            l::ENTRY_NEW => l::entry_new(self, this),
            l::STAGE_LOAD => {
                let (n, tail) = (Self::int_of(args, 0), Self::text_of(args, 1));
                l::stage_load(self, this, n as i32, &tail)
            }
            l::STAGE_QUICK => {
                let (n, tail) = (Self::int_of(args, 0), Self::text_of(args, 1));
                l::stage_quick(self, this, n as i32, &tail)
            }
            l::STAGE_UNPACK => {
                let (n, tail) = (Self::int_of(args, 0), Self::text_of(args, 1));
                l::stage_unpack(self, n as i32, &tail)
            }
            l::AUTOSAVE_LOAD => {
                let module = Self::int_of(args, 0);
                l::autosave_load(self, this, module);
                0
            }
            c::CREATE_DIRECTORY => {
                let alias = Self::text_of(args, 0);
                match self.folder_of(&alias) {
                    Some((dir, true)) if self.writable(&dir) => {
                        let existed = dir.is_dir();
                        let _ = std::fs::create_dir_all(&dir);
                        self.say(format!("load: {} {} ({})", String::from_utf8_lossy(&alias), if existed { "was there" } else { "made" }, dir.display()));
                        u32::from(!existed)
                    }
                    _ => {
                        self.say(format!("load: won't make {}", String::from_utf8_lossy(&alias)));
                        0
                    }
                }
            }
            c::CLEAN_DIRECTORY | c::NUKE_DIRECTORY => {
                let alias = Self::text_of(args, 0);
                match self.folder_of(&alias) {
                    Some((dir, true)) if self.writable(&dir) => {
                        if f == c::NUKE_DIRECTORY {
                            let _ = std::fs::remove_dir_all(&dir);
                        } else {
                            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                                let p = e.path();
                                let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
                            }
                        }
                        self.say(format!("load: {} {}", String::from_utf8_lossy(&alias), if f == c::NUKE_DIRECTORY { "removed" } else { "emptied" }));
                    }
                    _ => self.say(format!("load: won't empty {}", String::from_utf8_lossy(&alias))),
                }
                1
            }
            c::RENAME => {
                let (from, to) = (PathBuf::from(String::from_utf8_lossy(&Self::text_of(args, 0)).as_ref()), PathBuf::from(String::from_utf8_lossy(&Self::text_of(args, 1)).as_ref()));
                if self.writable(&from) && self.writable(&to) && std::fs::rename(&from, &to).is_ok() {
                    self.decided.staged = true;
                    self.say(format!("load: FUTUREGAME: renamed over GAMEINPROGRESS: ({})", to.display()));
                    0
                } else {
                    self.say(format!("load: rename {} to {} refused or failed", from.display(), to.display()));
                    u32::MAX
                }
            }
            c::ERF_NEW => this,
            c::ERF_OPEN => {
                let path = Self::text_of(args, 0);
                self.erf = self.folder_of(&path).map(|(p, _)| p.with_extension("sav"));
                0
            }
            c::GET_LOAD_STEP => u32::from(crate::loadbar::STEPS[0]),
            c::ERF_UNPACK => {
                let (to, base, span) = (Self::text_of(args, 1), Self::int_of(args, 4), Self::int_of(args, 5));
                self.unpack(&to, base, span);
                if to.as_slice() == l::IN_PROGRESS {
                    self.decided.staged = true;
                }
                1
            }
            c::FILE_COPY => {
                let (from, to) = (Self::text_of(args, 0), Self::text_of(args, 1));
                let src = self.folder_of(&from).map(|(p, _)| p.with_extension("ifo"));
                match (src, self.folder_of(&to)) {
                    (Some(src), Some((dst, true))) if self.writable(&dst) => {
                        let dst = dst.with_extension("ifo");
                        let ok = std::fs::copy(&src, &dst).is_ok();
                        self.say(format!("load: {} {} to {}", src.display(), if ok { "copied" } else { "could not be copied" }, dst.display()));
                        u32::from(ok)
                    }
                    _ => {
                        self.say(format!("load: won't copy {} to {}", String::from_utf8_lossy(&from), String::from_utf8_lossy(&to)));
                        0
                    }
                }
            }
            c::ADD_RESOURCE_DIRECTORY => {
                let folder = Self::text_of(args, 0);
                if let Some((dir, _)) = self.folder_of(&folder) {
                    self.resource_dirs.push(dir);
                }
                1
            }
            c::REMOVE_RESOURCE_DIRECTORY => {
                let folder = Self::text_of(args, 0);
                if let Some((dir, _)) = self.folder_of(&folder) {
                    self.resource_dirs.retain(|d| *d != dir);
                }
                1
            }
            c::LOAD_TABLE_INFO => {
                self.say("load: the party table read (CSWPartyTable::LoadTableInfo)".into());
                0
            }
            c::GFF_NEW => {
                self.nfo = self.resource_dirs.iter().rev().find_map(|d| std::fs::read(d.join("savenfo.res")).ok()).and_then(|b| Gff::parse(&b).ok());
                if self.nfo.is_none() {
                    self.say("load: no savenfo.res in the folder added".into());
                }
                this
            }
            // GetStructFromStruct: AUTOSAVEPARAMS from savenfo.res's top struct, and
            // STATUSSUMMARY, which the host does not model (the summary screen after a load is not the viewer's).
            c::GFF_STRUCT => {
                let label = String::from_utf8_lossy(&Self::text_of(args, 2)).into_owned();
                if label != "AUTOSAVEPARAMS" {
                    return 0;
                }
                self.params_struct = self.nfo.as_ref().and_then(|g| match g.root.get(&label) {
                    Some(Value::Struct(s)) => Some((**s).clone()),
                    _ => None,
                });
                u32::from(self.params_struct.is_some())
            }
            c::PARAMS_NEW => {
                for (offset, _) in tsl_render::saveload_flow::PARAM_STRINGS {
                    self.texts.insert(l::LOCAL_PARAMS + offset, Vec::new());
                }
                for k in (0x40..0x80).step_by(4) {
                    self.write(l::LOCAL_PARAMS + k, 0);
                }
                0
            }
            c::PARAMS_READ => {
                let gff = Self::int_of(args, 0);
                tsl_render::saveload_flow::read_autosave_params(self, l::LOCAL_PARAMS, gff, 1);
                0
            }
            p::READ_BYTE | p::READ_WORD | p::READ_DWORD => {
                let label = Self::text_of(args, 1);
                let default = Self::int_of(args, 3);
                self.params_field(&label).and_then(|v| v.as_int()).map_or(default, |v| v as u32)
            }
            c::MOVE_TO_WAYPOINT => {
                let w = String::from_utf8_lossy(&Self::text_of(args, 0)).into_owned();
                self.say(format!("load: the move-to waypoint {w:?}"));
                self.decided.waypoint = Some(w);
                0
            }
            c::MOVE_TO_TIME => {
                let t: [u32; 7] = std::array::from_fn(|i| Self::int_of(args, i));
                self.say(format!("load: the world time {:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}", t[0], t[1], t[2], t[3], t[4], t[5], t[6]));
                self.decided.time = Some(t);
                0
            }
            c::PAUSED_TIME_OF_DAY => {
                self.decided.paused_time = Some(Self::int_of(args, 0));
                0
            }
            c::PAUSED_CALENDAR_DAY => {
                let day = Self::int_of(args, 0);
                self.decided.paused_day = Some(day);
                self.say(format!("load: the clock paused at day {day} time {}", self.decided.paused_time.unwrap_or(0)));
                0
            }
            c::QUEUE_MOVIE => {
                let m = String::from_utf8_lossy(&Self::text_of(args, 0)).into_owned();
                if !m.is_empty() {
                    self.say(format!("load: movie {m} queued"));
                }
                self.decided.movies.push(m);
                0
            }
            c::LOAD_MUSIC => {
                let m = String::from_utf8_lossy(&Self::text_of(args, 0)).into_owned();
                if !m.is_empty() {
                    self.say(format!("load: the load music {m}"));
                }
                self.decided.music = Some(m);
                0
            }
            c::LOAD_SCREEN => {
                let m = String::from_utf8_lossy(&Self::text_of(args, 0)).into_owned();
                self.say(format!("load: the load screen for {m}"));
                0
            }
            c::LOAD_BAR => {
                // Every value kept; a line when the bar moves (the unpack's progress sets it once a resource).
                let v = Self::int_of(args, 0);
                if self.decided.bar.last() != Some(&v) {
                    self.say(format!("load: bar {v}"));
                }
                self.decided.bar.push(v);
                0
            }
            c::NEXT_HINT => 0,
            c::START_MODULE => {
                let m = String::from_utf8_lossy(&Self::text_of(args, 0)).into_owned();
                self.say(format!("load: module {m} started"));
                self.decided.start_module = Some(m);
                0
            }
            c::LOAD_GAME => {
                let (n, tail) = (Self::int_of(args, 0) as i32, Self::text_of(args, 1));
                let folder = String::from_utf8_lossy(&l::folder_name(n, &tail)).into_owned();
                self.say(format!("load: the client app loads {folder}"));
                self.decided.load = Some(self.saves.join(folder));
                0
            }
            c::FILE_OPEN | c::FILE_WRITE | c::FILE_FLUSH => {
                self.say("load: won't write a CORRUPT marker into the saves folder".into());
                0
            }
            c::CLIENT_TIMER | c::SERVER_TIMER => this.wrapping_add(0x100),
            _ => 0,
        }
    }
}

impl WorldHost for LoadHost {
    fn read(&mut self, at: u32) -> u32 {
        u32::from_le_bytes([0, 1, 2, 3].map(|i| self.read_byte(at.wrapping_add(i))))
    }
    fn read_word(&mut self, at: u32) -> u16 {
        u16::from_le_bytes([self.read_byte(at), self.read_byte(at.wrapping_add(1))])
    }
    fn read_byte(&mut self, at: u32) -> u8 {
        self.mem.get(&at).copied().unwrap_or(0)
    }
    fn write(&mut self, at: u32, value: u32) {
        self.poke(at, value);
    }
    fn write_word(&mut self, at: u32, value: u16) {
        for (i, b) in value.to_le_bytes().into_iter().enumerate() {
            self.mem.insert(at.wrapping_add(i as u32), b);
        }
    }
    fn write_byte(&mut self, at: u32, value: u8) {
        self.mem.insert(at, value);
    }
    fn text(&mut self, at: u32) -> Vec<u8> {
        self.texts.get(&at).cloned().unwrap_or_default()
    }
    fn set_text(&mut self, at: u32, text: &[u8]) {
        self.texts.insert(at, text.to_vec());
    }
    fn empty_text(&mut self, at: u32) {
        self.texts.insert(at, Vec::new());
    }
    fn call(&mut self, f: u32, this: u32, args: &[Arg]) -> u32 {
        self.answer(f, this, args)
    }
    fn call_float(&mut self, _f: u32, _this: u32, _args: &[Arg]) -> f32 {
        // the GUI's scale: the viewer's GUI is at its 1:1 size.
        1.0
    }
    fn call_string(&mut self, f: u32, this: u32, args: &[Arg]) -> (u32, Vec<u8>) {
        match f {
            c::RESOLVE => {
                let alias = Self::text_of(args, 1);
                let path = self.folder_of(&alias).map(|(p, _)| format!("{}\\", p.display())).unwrap_or_default();
                (0, path.into_bytes())
            }
            p::READ_STRING => {
                let (label, default) = (Self::text_of(args, 2), Self::text_of(args, 4));
                let text = match self.params_field(&label) {
                    Some(Value::String(s)) => s.as_bytes().to_vec(),
                    _ => default,
                };
                (1, text)
            }
            _ => {
                let eax = self.answer(f, this, args);
                (eax, tsl_net::client::world_host::string_before(args))
            }
        }
    }
    fn message(&mut self) -> u32 {
        0
    }
    fn call_out(&mut self, f: u32, this: u32, args: &[Arg], _local: &mut u32) -> u32 {
        self.answer(f, this, args)
    }
    fn call_resref(&mut self, f: u32, this: u32, args: &[Arg]) -> (u32, [u8; 16]) {
        let given = args.iter().find_map(|a| if let Arg::ResRef(r) = a { Some(*r) } else { None }).unwrap_or([0; 16]);
        (self.answer(f, this, args), given)
    }
    fn loc_text(&mut self, _loc: &tsl_net::loc::LocWire) -> Vec<u8> {
        Vec::new()
    }
}

/// The session's staging directory (GAMEINPROGRESS:, FUTUREGAME:, TEMP:), under the system's temporary folder: one
/// per process and thread (the viewer loads on one thread; the tests' threads stage apart).
pub fn staging_dir() -> PathBuf {
    let thread = format!("{:?}", std::thread::current().id()).chars().filter(char::is_ascii_digit).collect::<String>();
    std::env::temp_dir().join(format!("redemption-load-{}-{thread}", std::process::id()))
}

/// The save screen's Load of the slot `dir` (a folder of `saves`) in game, the confirmation box answered (
/// set ): over the host. `None` when `dir` is not a folder of `saves`.
pub fn screen_load(saves: &Path, dir: &Path, staging: &Path) -> Option<LoadHost> {
    let folder = dir.file_name()?.to_string_lossy().into_owned();
    if dir.parent().map(|p| p.canonicalize().ok()) != Some(saves.canonicalize().ok()) {
        return None;
    }
    let mut h = LoadHost::new(saves, staging);
    h.write(SCREEN + 0x1e40, 1);
    h.load_data(ENTRY, folder.as_bytes());
    println!("load: the Load button on {folder} (flags {:#x})", h.read(ENTRY + 0x1d0));
    l::load_button(&mut h, SCREEN, ENTRY);
    Some(h)
}

/// F5 (input event 0x107): the quick load over the host.
pub fn quick_load(saves: &Path, staging: &Path) -> LoadHost {
    let mut h = LoadHost::new(saves, staging);
    println!("load: the quick load over {}", saves.display());
    l::quick_load(&mut h, GUI);
    if h.decided.load.is_none() {
        h.say("load: no quick save (no folder numbered 0)".into());
    }
    h
}

/// The quick load's decision, kept for the reopen that follows (Session::open does not stage the slot again).
static QUICK: std::sync::Mutex<Option<(PathBuf, Decided)>> = std::sync::Mutex::new(None);

pub fn keep_quick(dir: &Path, decided: Decided) {
    *QUICK.lock().unwrap() = Some((dir.to_path_buf(), decided));
}

/// What the quick load decided for `dir`, once.
pub fn take_quick(dir: &Path) -> Option<Decided> {
    let mut q = QUICK.lock().unwrap();
    if q.as_ref().is_some_and(|(d, _)| d == dir) { q.take().map(|(_, d)| d) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tsl-load-host-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn slot(saves: &Path, name: &str) {
        let d = saves.join(name);
        std::fs::create_dir_all(&d).unwrap();
        let erf = tsl_formats::erf::write(
            b"SAV ",
            &[
                (tsl_formats::ResRef::new("module"), tsl_formats::restype::ResType::from_extension("ifo").unwrap(), b"IFO".to_vec()),
                (tsl_formats::ResRef::new("201tel"), tsl_formats::restype::ResType::from_extension("sav").unwrap(), b"SAV".to_vec()),
            ],
        );
        std::fs::write(d.join("SAVEGAME.sav"), erf).unwrap();
    }

    /// F5 over a saves folder: the first folder numbered 0 staged under the session's directory (FUTUREGAME:
    /// unpacked, GAMEINPROGRESS: nuked and renamed over), the client app's load of it; the saves folder untouched.
    #[test]
    fn the_quick_load_stages_slot_0_in_the_session_directory() {
        let root = temp("quick");
        let saves = root.join("saves");
        slot(&saves, "000005 - Game4");
        slot(&saves, "000000 - QUICKSAVE");
        let staging = root.join("staging");
        let h = quick_load(&saves, &staging);
        assert_eq!(h.decided.load.as_deref(), Some(saves.join("000000 - QUICKSAVE").as_path()));
        assert!(h.decided.staged, "{:?}", h.lines);
        assert_eq!(std::fs::read(staging.join("gameinprogress").join("module.ifo")).unwrap(), b"IFO");
        assert!(!staging.join("futuregame").exists(), "renamed over");
        let mut in_saves: Vec<_> = std::fs::read_dir(&saves).unwrap().flatten().map(|e| e.file_name()).collect();
        in_saves.sort();
        assert_eq!(in_saves.len(), 2, "nothing written next to the saves");
        // progress: with base 0 and the load step's weight (10) as its span.
        assert_eq!(h.decided.bar, [0, 5, 10]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// No folder numbered 0: nothing loaded, nothing staged.
    #[test]
    fn no_quick_save_loads_nothing() {
        let root = temp("none");
        let saves = root.join("saves");
        slot(&saves, "000005 - Game4");
        let h = quick_load(&saves, &root.join("staging"));
        assert!(h.decided.load.is_none() && !h.decided.staged);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The aliases: SAVES: is the saves folder and never writable; the staging aliases are under the session's
    /// directory; anything else is refused.
    #[test]
    fn the_aliases_map_to_the_saves_and_the_session_directory() {
        let h = LoadHost::new(Path::new("C:/x/saves"), Path::new("C:/t/s"));
        assert_eq!(h.folder_of(b"SAVES:000001 - AUTOSAVE\\SAVEGAME"), Some((PathBuf::from("C:/x/saves/000001 - AUTOSAVE/SAVEGAME"), false)));
        assert_eq!(h.folder_of(b"GAMEINPROGRESS:"), Some((PathBuf::from("C:/t/s/gameinprogress"), true)));
        assert_eq!(h.folder_of(b"TEMP:pifo").map(|p| p.0), Some(PathBuf::from("C:/t/s/temp/pifo")));
        assert_eq!(h.folder_of(b"OVERRIDE:"), None);
        assert!(!h.writable(Path::new("C:/x/saves/000001 - AUTOSAVE")));
    }
}
