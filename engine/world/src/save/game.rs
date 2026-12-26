//! A whole saved game in tsl-world: loaded from a save folder, and written as
//! CServerExoAppInternal::SaveGame and the steps runs write one.
//!
//! The game keeps the state of every module the party has been to in GAMEINPROGRESS (a folder)
//! a <module>.sav each, written when the party leaves a module, beside the party's files
//! (availnpcN.utc, availpupN.utc, inventory.res, pc.utc, repute.fac). Saving:
//! 1. : the current module's state, if modulesave.2da includes it
//! (IncludeModuleInSave): SaveModuleInProgress's <module>.sav (module.ifo, the GIT, the ARE)
//! and GAMEINPROGRESS:REPUTE
//! 2. : CSWPartyTable::UpdateMembers (each NPC and puppet in the world:
//! AVAILNPCn / AVAILPUPn.utc), UpdateInventory (INVENTORY.res), SaveTableInfo
//! (PARTYTABLE.res, in the save's folder)
//! 3. CSWGlobalVariableTable::Save: GLOBALVARS.res
//! 4. savenfo.res (the load screen's entry)
//! 5. SAVEGAME.sav: CERFFile::ImportFiles of every GAMEINPROGRESS file, in the folder's order
//! (FindFirstFile's: NTFS orders names by their uppercase).
//!
//! What the save doesn't rewrite (other modules' states, pc.utc, a party member who isn't in the
//! world) is copied from GAMEINPROGRESS as it is. Here GAMEINPROGRESS is the loaded save's
//! SAVEGAME.sav entries.


use crate::area::Area;
use crate::creature::Creature;
use crate::gff::{File, Reader, Reads};
use crate::git::{Git, Resources, load_saved_creature};
use crate::item::Item;
use crate::loc::Talk;
use crate::object::{INVALID, ObjectId};
use crate::rules::Rules;

use super::gff::{F, Out, Raw, read_raw, write_gff};
use super::git::{AreaMapData, AreaSound, GitCtx, Objects, Source, area_order, load_map, load_properties, save_git};
use super::module::{IfoParts, ModuleInfo, module_sav, save_ifo};
use super::objects::Ctx;

/// Resource types in a save.
pub mod restype {
    pub const RES: u16 = 0;
    pub const ARE: u16 = 2012;
    pub const IFO: u16 = 2014;
    pub const GIT: u16 = 2023;
    pub const UTC: u16 = 2027;
    pub const FAC: u16 = 2038;
    pub const SAV: u16 = 2057;
}

/// A file in an ERF: (name, type, bytes).
pub type Entry = (String, u16, Vec<u8>);

/// An ERF's entries, from its bytes.
pub fn erf_entries(bytes: &[u8]) -> Option<Vec<Entry>> {
    let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if bytes.get(4..8) != Some(b"V1.0") {
        return None;
    }
    let (count, keys, resources) = (word(0x10)?, word(0x18)?, word(0x1c)?);
    (0..count)
        .map(|i| {
            let key = bytes.get(keys + 24 * i..keys + 24 * i + 24)?;
            let name: String = key[..16].iter().take_while(|&&b| b != 0).map(|&b| b as char).collect();
            let restype = u16::from_le_bytes([key[20], key[21]]);
            let (at, size) = (word(resources + 8 * i)?, word(resources + 8 * i + 4)?);
            Some((name, restype, bytes.get(at..at.checked_add(size)?)?.to_vec()))
        })
        .collect()
}

/// A module's state: the module, its area and objects, its players, as tsl-world loads them
/// from its .sav (LoadModuleStart, LoadLimboCreatures, the area's LoadAreaHeader and LoadGIT,
/// the players' creatures from Mod_PlayerList), and the files as stored for what the world
/// carries.
pub struct ModuleState {
    pub name: String,
    pub info: ModuleInfo,
    pub area_name: String,
    pub area: Area,
    pub sound: AreaSound,
    pub area_map: Option<AreaMapData>,
    pub git: Git,
    pub limbo: Vec<Creature>,
    /// (community name, primary player, creature).
    pub players: Vec<(Vec<u8>, u32, Creature)>,
    pub ifo_raw: Out,
    pub git_raw: Out,
    pub are: Option<Vec<u8>>,
    /// The archive's header date.
    pub build: (u32, u32),
    /// The objects in `git` are already in the area's list order (a simulation's area keeps
    /// the list as AddObjectToArea builds it), so SaveGIT takes them as they are instead of
    /// putting them through `area_order`.
    pub listed: bool,
    /// Whether the players' level-up records (LvlStatList) are written: SaveClassInfo writes them for a
    /// creature whose stats say IsPC only while the party table's is -1. A simulation sets it from its party
    /// table; None keeps what each player's carried struct has (a loaded state's own).
    pub level_records: Option<bool>,
}

impl ModuleState {
    /// The module's .sav archive (`bytes`) into tsl-world.
    pub fn load(name: &str, bytes: &[u8], res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> Option<ModuleState> {
        let entries = erf_entries(bytes)?;
        Self::from_entries(name, &entries, super::erf::build_date(bytes).unwrap_or((0, 0)), res, talk, rules)
    }

    /// A module's state from its three files (`<area>.git`, `<area>.are` and `Module.ifo`) as
    /// a .sav archive holds them, or as a module's own resources do: the same loaders.
    pub fn from_entries(name: &str, entries: &[Entry], build: (u32, u32), res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> Option<ModuleState> {
        let find = |t: u16| entries.iter().find(|e| e.1 == t);
        let ifo_bytes = &find(restype::IFO)?.2;
        let (git_name, _, git_bytes) = find(restype::GIT)?;
        let are = find(restype::ARE).map(|e| e.2.clone());
        let ifo_file = File::new(ifo_bytes)?;
        let info = ModuleInfo::load(&ifo_file, 0, talk);
        let mut ids = info.ids;
        let area_id = info.areas.first().map_or(INVALID, |a| a.1);
        let area_name = info.areas.first().map_or_else(|| git_name.to_ascii_lowercase(), |a| String::from_utf8_lossy(&crate::object::resref_text(&a.0)).into_owned());
        // LoadLimboCreatures: tsl-module's lift (git.rs `load_limbo_creatures`).
        let limbo = crate::git::load_limbo_creatures(&ifo_file, 0, &mut ids, res, talk, rules).creatures;
        let mut area = Area::new(area_id);
        if let Some(f) = are.as_deref().and_then(File::new) {
            area.load_header(&f, 0, talk);
        }
        let git_file = File::new(git_bytes)?;
        let git = area.load_git(&git_file, true, &mut ids, res, talk, rules);
        let mut sound = AreaSound::default();
        load_properties(&mut area, &mut sound, &git_file, 0);
        let area_map = load_map(&git_file, 0);
        let mut players = Vec::new();
        if let Some(list) = ifo_file.list(0, b"Mod_PlayerList") {
            for i in 0..ifo_file.list_count(&list) {
                if let Some(e) = ifo_file.list_element(&list, i) {
                    let community = ifo_file.text(e, "Mod_CommntyName", b"").1;
                    let primary = ifo_file.byte(e, "Mod_IsPrimaryPlr", 0).1 as u32;
                    players.push((community, primary, load_saved_creature(&ifo_file, e, &mut ids, res, talk, rules).0));
                }
            }
        }
        let mut info = info;
        info.ids = ids;
        Some(ModuleState {
            name: name.to_string(),
            info,
            area_name,
            area,
            sound,
            area_map,
            git,
            limbo,
            players,
            ifo_raw: read_raw(ifo_bytes)?.1,
            git_raw: read_raw(git_bytes)?.1,
            are,
            build,
            listed: false,
            level_records: None,
        })
    }

    /// The objects in the order the area's list holds them as loaded: each kind added in
    /// LoadGIT's order, each object where AddObjectToArea's search by x puts it (objects of
    /// equal x come out in the reverse of their GIT order).
    pub fn objects(&self) -> Objects<'_> {
        let listed = self.listed;
        fn ordered<T>(listed: bool, v: &[T], x: impl Fn(&T) -> u32) -> Vec<&T> {
            if listed {
                return v.iter().collect();
            }
            let xs: Vec<u32> = v.iter().map(&x).collect();
            area_order(&xs).into_iter().map(|i| &v[i]).collect()
        }
        let g = &self.git;
        Objects {
            creatures: ordered(listed, &g.creatures, |o| o.object.position[0]),
            items: ordered(listed, &g.items, |o| o.object.position[0]),
            doors: ordered(listed, &g.doors, |o| o.object.position[0]),
            triggers: ordered(listed, &g.triggers, |o| o.object.position[0]),
            encounters: ordered(listed, &g.encounters, |o| o.object.position[0]),
            waypoints: ordered(listed, &g.waypoints, |o| o.object.position[0]),
            sounds: ordered(listed, &g.sounds, |o| o.object.position[0]),
            placeables: ordered(listed, &g.placeables, |o| o.object.position[0]),
            stores: ordered(listed, &g.stores, |o| o.object.position[0]),
            area_effects: ordered(listed, &g.area_effects, |o| o.object.position[0]),
        }
    }

    /// CSWSArea::SaveGIT's file.
    pub fn write_git(&self, rules: &dyn Rules) -> (Out, Vec<u8>) {
        let source = Source::new(&self.git_raw);
        let positions = |id: ObjectId| self.position_of(id);
        let g = GitCtx { rules, source: Some(&source), sound: self.sound, area_map: self.area_map.as_ref(), position_of: &positions };
        let out = save_git(&self.area, &self.objects(), &g);
        let bytes = write_gff(b"GIT ", &out);
        (out, bytes)
    }

    /// module.ifo as SaveModuleIFOStart and write it.
    pub fn write_ifo(&self, rules: &dyn Rules) -> (Out, Vec<u8>) {
        let parts = IfoParts {
            limbo: self.limbo.iter().collect(),
            players: self.players.iter().map(|(n, p, c)| (n.clone(), *p, c)).collect(),
            level_records: self.level_records,
            source: Some(&self.ifo_raw),
        };
        let out = save_ifo(&self.info, &parts, &Ctx::new(rules));
        let bytes = write_gff(b"IFO ", &out);
        (out, bytes)
    }

    /// The module's .sav archive, dated `build`.
    pub fn write(&self, rules: &dyn Rules, build: (u32, u32)) -> Vec<u8> {
        let mut h = StateSave::new(self, rules, build, &|_| true);
        let file = tsl_module::save::archive_name(&tsl_module::module::resource_name(&self.name));
        tsl_module::save::open_archive(&mut h, tsl_module::save::FOLDER, &file);
        tsl_module::save::save_module_in_progress(&mut h);
        tsl_module::save::close_archive(&mut h, tsl_module::save::FOLDER, &file);
        h.written.unwrap_or_default()
    }

    /// An object's position (an area of effect following it).
    fn position_of(&self, id: ObjectId) -> Option<[u32; 3]> {
        let g = &self.git;
        g.creatures
            .iter()
            .map(|c| &c.object)
            .chain(self.players.iter().map(|p| &p.2.object))
            .chain(g.placeables.iter().map(|p| &p.object))
            .chain(g.doors.iter().map(|d| &d.object))
            .find(|o| o.id == id)
            .map(|o| o.position)
    }
}

struct StateSave<'a> {
    state: &'a ModuleState,
    rules: &'a dyn Rules,
    build: (u32, u32),
    include: &'a dyn Fn(&str) -> bool,
    open: bool,
    git: Option<Vec<u8>>,
    are: Option<Vec<u8>>,
    ifo: Option<Vec<u8>>,
    /// ran: repute.fac is written.
    factions: bool,
    /// The archive, once finished.
    written: Option<Vec<u8>>,
}

impl<'a> StateSave<'a> {
    fn new(state: &'a ModuleState, rules: &'a dyn Rules, build: (u32, u32), include: &'a dyn Fn(&str) -> bool) -> StateSave<'a> {
        StateSave { state, rules, build, include, open: false, git: None, are: None, ifo: None, factions: false, written: None }
    }
}

impl tsl_module::save::ModuleSave for StateSave<'_> {
    fn module(&mut self) -> Option<String> {
        Some(tsl_module::module::resource_name(&self.state.name))
    }
    fn include(&mut self, name: &str) -> bool {
        (self.include)(name)
    }
    fn set_saved_state(&mut self) {}
    fn delete_old(&mut self, _: &str) {}
    fn create_archive(&mut self, _: &str, _: u32) {
        self.open = true;
    }
    fn create_ifo(&mut self) -> bool {
        true
    }
    fn drop_archive(&mut self) {
        self.open = false;
    }
    fn save_ifo_start(&mut self) {}
    fn save_factions(&mut self) {
        self.factions = true;
    }
    fn has_archive(&mut self) -> bool {
        self.open
    }
    fn save_git(&mut self) {
        self.git = Some(self.state.write_git(self.rules).1);
    }
    fn load_bar(&mut self, _: u32) {}
    fn is_nwm(&mut self) -> bool {
        self.state.info.is_nwm != 0
    }
    fn save_are(&mut self) {
        self.are = self.state.are.clone();
    }
    fn save_ifo(&mut self, _: &str) {
        self.ifo = Some(self.state.write_ifo(self.rules).1);
    }
    fn finish_archive(&mut self) {
        let (git, ifo) = (self.git.take().unwrap_or_default(), self.ifo.take().unwrap_or_default());
        self.written = Some(module_sav(&self.state.area_name, &git, self.are.take().as_deref(), &ifo, self.build));
        self.open = false;
    }
}

/// A creature in a "UTC " file of its own (availnpcN.utc, pc.utc): SaveCreature into the
/// top-level struct, carrying from `carried` (the file as loaded).
pub fn write_creature_file(c: &Creature, carried: Option<&Out>, rules: &dyn Rules) -> Vec<u8> {
    let mut top = Out::new(u32::MAX);
    c.save_into(&mut top, &Ctx::new(rules).with(carried));
    write_gff(b"UTC ", &top)
}

/// GAMEINPROGRESS:PC (pc.utc): SwitchPlayerCharacter writes the player's own character with SaveCreature
/// into a "UTC " file while the party table's is -1, so SaveClassInfo writes its level-up records
/// (LvlStatList) whatever the table holds when the file is read or copied into a save later. `rules` answers as they did
/// at that moment (`WithPlayedNpc` with -1).
pub fn write_pc_file(c: &Creature, carried: Option<&Out>, rules: &dyn Rules) -> Vec<u8> {
    let mut top = Out::new(u32::MAX);
    c.save_into(&mut top, &Ctx { level_records: Some(true), ..Ctx::new(rules).with(carried) });
    write_gff(b"UTC ", &top)
}

/// The party's items file (UpdateInventory's "INV "), carrying per-item metadata only when a
/// carried element matches the item's `BaseItem` and `Tag` (so selling, consuming, equipping, or
/// reordering items never shifts another item's `Cost` onto the wrong item).
pub fn write_inventory(items: &[Item], carried: Option<&Out>, rules: &dyn Rules) -> Vec<u8> {
    let matches_item = |elem: &Out, item: &Item| -> bool {
        let same_base = elem.value("BaseItem") == Some(item.base_item);
        let same_tag = match elem.get("Tag") {
            Some(F::Data(_, d)) if d.len() >= 4 => d[4..].eq_ignore_ascii_case(&item.object.tag),
            _ => item.object.tag.is_empty(),
        };
        same_base && same_tag
    };
    let carried_list = match carried.and_then(|c| c.get("ItemList")) {
        Some(F::List(l)) => Some(l.as_slice()),
        _ => None,
    };
    let elements: Vec<Out> = items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let mut e = Out::new(0);
            let element = carried_list.and_then(|l| {
                l.get(i)
                    .filter(|elem| matches_item(elem, item))
                    .or_else(|| l.iter().find(|elem| matches_item(elem, item)))
            });
            item.save_into(&mut e, &Ctx::new(rules).with(element));
            e
        })
        .collect();
    super::party::write_inventory(&elements)
}

/// The GAMEINPROGRESS files as CERFFile::ImportFiles takes them: FindFirstFile's order, names
/// compared uppercased (NTFS's order).
pub fn import_order(files: &mut [Entry]) {
    fn ext(t: u16) -> &'static str {
        match t {
            restype::RES => "res",
            restype::ARE => "are",
            restype::IFO => "ifo",
            restype::GIT => "git",
            restype::UTC => "utc",
            restype::FAC => "fac",
            restype::SAV => "sav",
            _ => "",
        }
    }
    files.sort_by_key(|(name, t, _)| format!("{name}.{}", ext(*t)).to_ascii_uppercase());
}

/// The raw top-level struct of a GFF entry, if it's one.
pub fn raw(bytes: &[u8]) -> Option<Out> {
    Raw::new(bytes)?.read(0)
}

/// A save folder's files.
pub const INFO_FILE: &str = "savenfo.res";
pub const GLOBALS_FILE: &str = "GLOBALVARS.res";
pub const PARTY_FILE: &str = "PARTYTABLE.res";
pub const GAME_FILE: &str = "SAVEGAME.sav";
pub const SCREEN_FILE: &str = "Screen.tga";

/// A party member in the world: its file's name (availnpcN, availpupN), its creature and the
/// file as loaded.
pub struct Member {
    pub file: String,
    pub creature: Creature,
    pub raw: Out,
}

/// A whole saved game in tsl-world (see the module docs).
pub struct SavedGame {
    /// savenfo.res as stored (the load screen's entry; `set_info` changes what a save sets).
    pub info: Out,
    pub globals: Option<super::globals::GlobalTable>,
    /// PARTYTABLE.res as stored (the party table isn't modelled by tsl-world yet).
    pub party: Option<Out>,
    /// GAMEINPROGRESS: SAVEGAME.sav's entries, in its order.
    pub in_progress: Vec<Entry>,
    /// The module the save was made in, if its state is there.
    pub module: Option<ModuleState>,
    /// The NPCs and puppets in the party (PT_MEMBERS, PT_PUPPETS), as UpdateMembers saves them.
    pub members: Vec<Member>,
    /// Module states a simulation holds (the module it is in and those it left), written over
    /// the archive's entries of the same names when the save is made.
    pub states: Vec<ModuleState>,
    /// The party's items (inventory.res), and the file as loaded.
    pub inventory: Option<(Vec<Item>, Out)>,
    pub screen: Option<Vec<u8>>,
    /// SAVEGAME.sav's header date.
    pub build: (u32, u32),
    /// The folder's other files, carried as they are: pifo.ifo (the transition autosave's
    /// player file: CServerExoAppInternal::DoPCAutosave, copies TEMP:pifo, the
    /// players' SaveCreature in a Mod_PlayerList by, into the folder, and the
    /// load, copies it back; the save path proper never writes it).
    pub extra: Vec<(String, Vec<u8>)>,
}

/// The list `label`'s elements' `field` values.
fn list_values(top: &Out, label: &str, field: &str) -> Vec<u32> {
    match top.get(label) {
        Some(F::List(items)) => items.iter().filter_map(|e| e.value(field)).collect(),
        _ => Vec::new(),
    }
}

/// savenfo.res as a manual save writes it (`SavedGame::set_nfo`), over the loaded file's
/// carried fields: fields (tsl-module's `save_steps::save_info`, through
/// `orchestration::save_info_out`).
pub fn nfo_out(old: &Out, nfo: &Nfo) -> Out {
    super::orchestration::save_info_out(nfo, old)
}

/// What a manual save puts in savenfo.res (`SavedGame::set_nfo`).
#[derive(Clone, Debug, Default)]
pub struct Nfo {
    /// The area's name (CSWSArea's loc string, its first language).
    pub area_name: Vec<u8>,
    pub last_module: Vec<u8>,
    pub pc_name: Vec<u8>,
    /// GetTotalPlayedSeconds.
    pub played: u32,
    /// CHEATUSED: bit 0 the cheat flag, bit 1 the modded flag.
    pub cheat: u8,
    pub name: Vec<u8>,
    /// A FILETIME of the local clock.
    pub timestamp: u64,
    pub number: u32,
    /// The party's portraits, the player's first (at most three are written).
    pub portraits: Vec<String>,
}

impl SavedGame {
    /// The base of a game that was never saved (a new game's first save): what the game's save
    /// path has to start from when GAMEINPROGRESS holds only what the session wrote into it. No
    /// savenfo.res fields (the save's steps write them all: `set_nfo`), the global variable table
    /// globalcat.2da builds (`globals::from_globalcat`, the values set over it by the caller),
    /// `party` as PARTYTABLE.res's struct (`PartyTable::cleared`'s, filled by the caller), an
    /// empty GAMEINPROGRESS (the module states, the party's files and items are put in by the
    /// save's steps), no screenshot, no other files; the archive dated `build`.
    pub fn new_game(globalcat: Option<&[u8]>, party: Out, build: (u32, u32)) -> SavedGame {
        SavedGame {
            info: Out::new(u32::MAX),
            globals: globalcat.and_then(super::globals::from_globalcat),
            party: Some(party),
            in_progress: Vec::new(),
            module: None,
            members: Vec::new(),
            states: Vec::new(),
            inventory: None,
            screen: None,
            build,
            extra: Vec::new(),
        }
    }

    /// A save folder into tsl-world. `globalcat` is globalcat.2da (the global variables'
    /// catalogue, which the table is built from before the save's values are read).
    pub fn load(dir: &std::path::Path, globalcat: Option<&[u8]>, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> Result<SavedGame, String> {
        let read = |name: &str| std::fs::read(dir.join(name)).ok();
        let info_bytes = read(INFO_FILE).ok_or(format!("no {INFO_FILE}"))?;
        let info = raw(&info_bytes).ok_or(format!("{INFO_FILE}: not a GFF"))?;
        let globals = match read(GLOBALS_FILE) {
            Some(bytes) => {
                let mut table = globalcat.and_then(super::globals::from_globalcat).unwrap_or_else(super::globals::new_table);
                super::globals::load(&mut table, &bytes).ok_or(format!("{GLOBALS_FILE}: not a GFF"))?;
                Some(table)
            }
            None => None,
        };
        let party = read(PARTY_FILE).and_then(|b| raw(&b));
        let game = read(GAME_FILE).ok_or(format!("no {GAME_FILE}"))?;
        let in_progress = erf_entries(&game).ok_or(format!("{GAME_FILE}: not an ERF"))?;
        let build = super::erf::build_date(&game).unwrap_or((0, 0));
        let last_module = match info.get("LASTMODULE") {
            Some(F::Data(_, d)) if d.len() >= 4 => String::from_utf8_lossy(&d[4..]).to_ascii_lowercase(),
            _ => String::new(),
        };
        let module = in_progress
            .iter()
            .find(|e| e.1 == restype::SAV && e.0.eq_ignore_ascii_case(&last_module))
            .and_then(|e| ModuleState::load(&e.0, &e.2, res, talk, rules));
        let mut ids = module.as_ref().map(|m| m.info.ids).unwrap_or_default();
        let mut members = Vec::new();
        if let Some(p) = &party {
            let npcs = list_values(p, "PT_MEMBERS", "PT_MEMBER_ID").into_iter().map(|n| format!("availnpc{}", n as i32));
            let puppets = list_values(p, "PT_PUPPETS", "PT_PUPPET_ID").into_iter().map(|n| format!("availpup{}", n as i32));
            for file in npcs.chain(puppets) {
                let Some(entry) = in_progress.iter().find(|e| e.1 == restype::UTC && e.0.eq_ignore_ascii_case(&file)) else { continue };
                let Some(f) = File::new(&entry.2) else { continue };
                let (mut creature, _) = load_saved_creature(&f, 0, &mut ids, res, talk, rules);
                // Deduplicate PerceptionList by id so repeated load/save cycles do not accumulate dead duplicates.
                let mut seen_ids = std::collections::HashSet::with_capacity(creature.perception.len());
                creature.perception.retain(|p| seen_ids.insert(p.id));
                members.push(Member { file: entry.0.clone(), creature, raw: raw(&entry.2).unwrap_or_default() });
            }
        }
        let inventory = in_progress.iter().find(|e| e.1 == restype::RES && e.0.eq_ignore_ascii_case("inventory")).and_then(|e| {
            let f = File::new(&e.2)?;
            let items = match f.list(0, b"ItemList") {
                Some(l) => (0..f.list_count(&l))
                    .filter_map(|i| f.list_element(&l, i))
                    .map(|s| {
                        let mut item = Item::new(ids.allocate(false));
                        crate::git::load_item_data(&mut item, &f, s, &mut ids, res, talk, rules);
                        item
                    })
                    .collect(),
                None => Vec::new(),
            };
            Some((items, raw(&e.2)?))
        });
        let known = [INFO_FILE, GLOBALS_FILE, PARTY_FILE, GAME_FILE, SCREEN_FILE];
        let mut extra = Vec::new();
        if let Ok(rd) = std::fs::read_dir(dir) {
            let mut names: Vec<String> = rd.filter_map(|e| e.ok()).filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            for name in names.into_iter().filter(|n| !known.iter().any(|k| k.eq_ignore_ascii_case(n))) {
                if let Some(bytes) = read(&name) {
                    extra.push((name, bytes));
                }
            }
        }
        Ok(SavedGame { info, globals, party, in_progress, module, members, states: Vec::new(), inventory, screen: read(SCREEN_FILE), build, extra })
    }

    /// The GAMEINPROGRESS files after the save's steps: the current module's state (unless
    /// `include` says modulesave.2da leaves it out) and repute.fac (the factions
    /// as loaded, not modelled), each party member's file, the party's items. With
    /// `every_module`, every other module's state is loaded into tsl-world and written again
    /// too (the game copies them; this runs the savers over them).
    pub fn game_in_progress(&self, rules: &dyn Rules, build: (u32, u32), include: &dyn Fn(&str) -> bool, every_module: Option<(&dyn Resources, &dyn Talk)>) -> Vec<Entry> {
        let mut files = self.in_progress.clone();
        self.put_module_states(&mut files, rules, build, include, every_module);
        self.put_party(&mut files, rules);
        import_order(&mut files);
        files
    }

    /// part of GAMEINPROGRESS (the save's first step): the current module's state
    /// and repute.fac, the states a simulation holds, and with `every_module` every other state
    /// through tsl-world's loaders and savers.
    pub fn put_module_states(&self, files: &mut Vec<Entry>, rules: &dyn Rules, build: (u32, u32), include: &dyn Fn(&str) -> bool, every_module: Option<(&dyn Resources, &dyn Talk)>) {
        let mut put = |name: &str, t: u16, bytes: Vec<u8>| match files.iter_mut().find(|e| e.1 == t && e.0.eq_ignore_ascii_case(name)) {
            Some(e) => e.2 = bytes,
            None => files.push((name.to_string(), t, bytes)),
        };
        // (tsl-module's lift): the module's state and repute.fac.
        if let Some(m) = &self.module {
            let mut h = StateSave::new(m, rules, build, include);
            tsl_module::save::save_module_state(&mut h);
            if let Some(bytes) = h.written {
                put(&m.name, restype::SAV, bytes);
            }
            if h.factions
                && let Some(fac) = self.in_progress.iter().find(|e| e.1 == restype::FAC && e.0.eq_ignore_ascii_case("repute"))
                && let Some(top) = raw(&fac.2)
            {
                put("repute", restype::FAC, write_gff(b"FAC ", &top));
            }
        }
        for state in &self.states {
            // A state a simulation holds beside the save's own: the module's.sav as
            // writes it (unless modulesave.2da leaves it out).
            if include(&state.name) {
                put(&state.name, restype::SAV, state.write(rules, build));
            }
        }
        if let Some((res, talk)) = every_module {
            let current = self.module.as_ref().map(|m| m.name.clone()).unwrap_or_default();
            for e in files.iter_mut().filter(|e| e.1 == restype::SAV && !e.0.eq_ignore_ascii_case(&current)) {
                if let Some(state) = ModuleState::load(&e.0, &e.2, res, talk, rules) {
                    e.2 = state.write(rules, state.build);
                }
            }
        }
    }

    /// part (UpdateMembers, UpdateInventory): each party member's file and the
    /// party's items.
    pub fn put_party(&self, files: &mut Vec<Entry>, rules: &dyn Rules) {
        let mut put = |name: &str, t: u16, bytes: Vec<u8>| match files.iter_mut().find(|e| e.1 == t && e.0.eq_ignore_ascii_case(name)) {
            Some(e) => e.2 = bytes,
            None => files.push((name.to_string(), t, bytes)),
        };
        for m in &self.members {
            put(&m.file, restype::UTC, write_creature_file(&m.creature, Some(&m.raw), rules));
        }
        if let Some((items, top)) = &self.inventory {
            put("inventory", restype::RES, write_inventory(items, Some(top), rules));
        }
    }

    /// The save's files (name, bytes): SAVEGAME.sav, PARTYTABLE.res, GLOBALVARS.res,
    /// savenfo.res, the screenshot and the folder's other files (`extra`) as they were.
    pub fn files(&self, rules: &dyn Rules, build: (u32, u32), include: &dyn Fn(&str) -> bool, every_module: Option<(&dyn Resources, &dyn Talk)>) -> Vec<(String, Vec<u8>)> {
        let mut out = vec![(GAME_FILE.to_string(), super::erf::write_erf(b"MOD ", &self.game_in_progress(rules, build, include, every_module), build))];
        if let Some(p) = &self.party {
            out.push((PARTY_FILE.to_string(), super::party::write_party_table(p)));
        }
        if let Some(g) = &self.globals {
            out.push((GLOBALS_FILE.to_string(), super::globals::write_table(g)));
        }
        out.push((INFO_FILE.to_string(), write_gff(b"NFO ", &self.info)));
        if let Some(s) = &self.screen {
            out.push((SCREEN_FILE.to_string(), s.clone()));
        }
        out.extend(self.extra.iter().cloned());
        out
    }

    /// savenfo.res as a manual save writes it: AREANAME
    /// LASTMODULE, TIMEPLAYED, CHEATUSED, SAVEGAMENAME, TIMESTAMP, PCNAME, SAVENUMBER
    /// GAMEPLAYHINT, STORYHINT0-9, LIVE1-6 and LIVECONTENT (a PC save has none), and the
    /// party's PORTRAITn. LASTMODULE, PCNAME and the hints stay what the loaded file had (an
    /// autosave's file has no hints: zero); PT_PLAYEDSECONDS in the carried party table takes
    /// the played seconds, as SaveTableInfo sets it from GetTotalPlayedSeconds before the
    /// file is written.
    pub fn set_nfo(&mut self, nfo: &Nfo) {
        self.info = nfo_out(&self.info, nfo);
        if let Some(party) = self.party.as_mut() {
            for (label, f) in party.fields.iter_mut() {
                if label == "PT_PLAYEDSECONDS" {
                    *f = F::Value(crate::gff::DWORD, nfo.played);
                }
            }
        }
        // pifo.ifo belongs to a transition autosave only.
        self.extra.retain(|(n, _)| !n.eq_ignore_ascii_case("pifo.ifo"));
    }

    /// savenfo.res's fields a save sets: its name (SAVEGAMENAME), number
    /// (SAVENUMBER) and time (TIMESTAMP, a FILETIME). A field the stored info hasn't is left
    /// out.
    pub fn set_info(&mut self, name: Option<&[u8]>, number: Option<u32>, timestamp: Option<u64>) {
        for (label, f) in self.info.fields.iter_mut() {
            match label.as_str() {
                "SAVEGAMENAME" => {
                    if let Some(n) = name {
                        *f = F::Data(crate::gff::STRING, super::gff::string_data(n));
                    }
                }
                "SAVENUMBER" => {
                    if let Some(n) = number {
                        *f = F::Value(crate::gff::DWORD, n);
                    }
                }
                "TIMESTAMP" => {
                    if let Some(t) = timestamp {
                        *f = F::Data(crate::gff::DWORD64, t.to_le_bytes().to_vec());
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loc::NoTalk;
    use crate::placeable::Placeable;
    use crate::rules::NoRules;

    #[test]
    fn save_preserves_upgrade_slot_zero_placeable_template_and_inventory_costs() {
        // 1. UpgradeSlot0 == 0 must survive save/reload (not dropped by `v != 0`).
        let mut item = Item::new(ObjectId(1));
        item.base_item = 1;
        item.object.tag = b"saber".to_vec();
        item.upgrade_slots[0] = 0;
        item.upgrade_slots[1] = 5;
        let mut out = Out::new(0);
        item.save_into(&mut out, &Ctx::new(&NoRules));
        assert_eq!(out.value("UpgradeSlot0"), Some(0));
        assert_eq!(out.value("UpgradeSlot1"), Some(5));
        assert_eq!(out.value("UpgradeSlot2"), None);
        let bytes = write_gff(b"UTI ", &out);
        let f = File::new(&bytes).unwrap();
        let mut back = Item::new(ObjectId(2));
        back.load_data(&f, 0, &NoTalk, &NoRules);
        assert_eq!(back.upgrade_slots[0], 0);
        assert_eq!(back.upgrade_slots[1], 5);
        assert_eq!(back.upgrade_slots[2], u32::MAX);

        // 2. Placeable preserves TemplateResRef and defaults IsBodyBagVisible to 1.
        let mut p = Placeable::new(ObjectId(3));
        p.template = crate::object::resref_of_text(b"plc_chest01");
        p.is_body_bag = 1;
        let pout = p.save(&Ctx::new(&NoRules));
        assert_eq!(pout.value("IsBodyBagVisible"), Some(1));
        let pbytes = write_gff(b"UTP ", &pout);
        let pf = File::new(&pbytes).unwrap();
        let mut pback = Placeable::new(ObjectId(4));
        pback.load(&pf, 0, &NoTalk, &NoRules);
        assert_eq!(pback.template, p.template);

        // 3. write_inventory does not copy item 0's Cost onto item 1 when item 0 is removed.
        let mut cheap = Out::new(0);
        cheap.int("BaseItem", 10);
        cheap.string("Tag", b"medpac");
        cheap.dword("Cost", 5);
        let mut carried = Out::new(u32::MAX);
        carried.list("ItemList", vec![cheap]);

        let mut saber = Item::new(ObjectId(5));
        saber.base_item = 8;
        saber.object.tag = b"lightsaber".to_vec();
        saber.add_cost = 9000;
        let inv_bytes = write_inventory(&[saber], Some(&carried), &NoRules);
        let inv_out = raw(&inv_bytes).unwrap();
        let Some(F::List(list)) = inv_out.get("ItemList") else { panic!("ItemList") };
        assert_ne!(list[0].value("Cost"), Some(5), "stale carried Cost leaked onto mismatched item");

        // 4. Fresh creature saved without carried keeps live HP, stealth_mode, and empty EffectList/SWVarTable.
        let mut c = Creature::new(ObjectId(6));
        c.object.max_hp = 80;
        c.object.current_hp = 65;
        c.stealth_mode = 1;
        let cbytes = write_creature_file(&c, None, &NoRules);
        let cout = raw(&cbytes).unwrap();
        assert_eq!(cout.value("CurrentHitPoints"), Some(65));
        assert_eq!(cout.value("MaxHitPoints"), Some(80));
        assert_eq!(cout.value("StealthMode"), Some(1));
        assert!(cout.get("EffectList").is_some());
        assert!(cout.get("SWVarTable").is_some());
        assert!(cout.get("ActionList").is_some());
    }
}
