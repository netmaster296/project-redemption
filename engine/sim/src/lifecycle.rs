//! The module lifecycle over tsl-sim's server, through tsl-module's lifts: the
//! module's resources (CSWSModule's constructor and its AddModuleResources; UnloadModule's
//! module deletion and its RemoveModuleResources), the module and area ids (the constructors'
//! AddInternalObject, per-area step), the module's state kept when the party
//! leaves and what leaving takes down (UnloadModule).
//!
//! The resource manager is the install's base tables (chitin.key, RIMS:, override and an
//! overlay's overrides), kept across module changes; CURRENTGAME: is a virtual folder holding
//! the module's own file, as CServerExoAppInternal::LoadModule copies it there for a module
//! entered from its install files. A module entered from a save's or an earlier visit's state
//! takes that state straight from the save (tsl-sim's loaders), not from CURRENTGAME:'s.sav
//! so the saved GIT, ARE and module.ifo the game would find there aren't among the tables.

use std::path::Path;

use tsl_module::{area, module, resman::SimResources, save, unload};
use tsl_resman::{Kind, ResMan};
use tsl_world::{ObjectId, ObjectIds};

use crate::server::Server;

/// The install's tables a module's are added to, as the game has them registered at start-up
/// (the ones tsl-sim reads: HD0:CHITIN, RIMS:, OVERRIDE) and an overlay's overrides
/// (redemption --resources).
pub fn base_resources(game: &Path) -> Result<ResMan, String> {
    let mut resman = ResMan::new(game);
    let err = |e: tsl_formats::Error| e.to_string();
    resman.add("OVERRIDE:", Kind::Directory, 0).map_err(err)?;
    resman.add("HD0:CHITIN", Kind::KeyFile, 0).map_err(err)?;
    resman.add("RIMS:", Kind::Directory, 0).map_err(err)?;
    tsl_resman::add_overlay_overrides(&mut resman).map_err(err)?;
    Ok(resman)
}

/// CSWSModule's constructor over tsl-sim: its AddModuleResources over the resource manager
/// (`SimResources`), its id from the counters.
struct SimModule<'a> {
    res: SimResources<'a>,
    ids: &'a mut ObjectIds,
    time: [u32; 2],
}

impl module::NewModule for SimModule<'_> {
    fn set_current_game_flag(&mut self, value: u32) {
        self.res.current_game = value;
    }
    fn current_game_flag(&mut self) -> u32 {
        self.res.current_game
    }
    fn add_module_resources(&mut self, resource_name: &str) {
        tsl_module::resources::add_module_resources(&mut self.res, resource_name);
    }
    fn set_ifo_resref(&mut self, _: &str, _: u32) {}
    fn add_object(&mut self) -> u32 {
        self.ids.allocate(false).0
    }
    fn world_time(&mut self) -> [u32; 2] {
        self.time
    }
}

/// A module made on `resman` (CSWSModule's constructor): CURRENTGAME: holds the module's file
/// as LoadModule copies it there, the constructor adds the module's tables and takes its id from
/// `ids`. A module in an overlay folder (redemption --resources, a port) is added whole instead
/// as no game would find it.
pub fn construct_module(resman: &mut ResMan, game: &Path, name: &str, ids: &mut ObjectIds, time: [u32; 2]) -> Result<module::Module, String> {
    let name = name.to_ascii_lowercase();
    if let Some(overlay) = tsl_resman::overlay_module(&name) {
        resman.add(&overlay, Kind::Encapsulated, 2).map_err(|e| e.to_string())?;
        return Ok(module::Module { id: ids.allocate(false).0, resource_name: module::resource_name(&name), is_save_game: 0, world_time: time, ifo: ("MODULE".into(), 0) });
    }
    let languages = tsl_module::resman::default_languages();
    let target = tsl_module::resman::load_target(game, &languages, &name).ok_or_else(|| format!("no module {name} (.mod or .rim) in {}", game.join("modules").display()))?;
    // MainLoop's copy: CURRENTGAME: holds the module's file.
    tsl_module::load::copy_module_file(&mut SimCopy { resman: &mut *resman }, &target.source, &target.destination);
    let mut h = SimModule { res: SimResources::new(resman), ids, time };
    Ok(module::construct(&mut h, &name, 0))
}

/// over tsl-sim: the copy into CURRENTGAME: is the virtual folder holding the
/// source (no file is written).
struct SimCopy<'a> {
    resman: &'a mut ResMan,
}

impl tsl_module::load::Copy for SimCopy<'_> {
    fn copy_file(&mut self, from: &str, _to: &str) -> bool {
        let from = std::path::PathBuf::from(from);
        if !from.is_file() {
            return false;
        }
        self.resman.set_virtual_folder("CURRENTGAME", vec![from]);
        true
    }
    fn file_attributes(&mut self, _: &str) -> u32 {
        0
    }
    fn set_file_attributes(&mut self, _: &str, _: u32) {}
}

/// ~CSWSModule over tsl-sim: what it does that the server has (RemoveModuleResources over the
/// resource manager); the rest is the game's memory.
struct SimTeardown<'a> {
    resman: &'a mut ResMan,
    name: String,
}

impl tsl_module::teardown::Teardown for SimTeardown<'_> {
    fn field(&mut self, _: usize) -> u32 {
        0
    }
    fn set_field(&mut self, _: usize, _: u32) {}
    fn release_ifo(&mut self) {}
    fn pop(&mut self, _: usize) -> Option<u32> {
        None
    }
    fn delete_entry(&mut self, _: usize, _: u32) {}
    fn find_area(&mut self, _: u32) -> bool {
        false
    }
    fn delete_area(&mut self) {}
    fn resource_name(&mut self) -> String {
        self.name.clone()
    }
    fn remove_module_resources(&mut self, name: &str) {
        let mut res = SimResources::new(self.resman);
        tsl_module::resources::remove_module_resources(&mut res, name);
    }
    fn clear_resource_name(&mut self) {
        self.name.clear();
    }
    fn free(&mut self, _: u32) {}
    fn empty_holder(&mut self, _: u32) {}
    fn delete_object(&mut self, _: u32) {}
    fn set_server_field(&mut self, _: usize, _: u32) {}
    fn destroy(&mut self, _: tsl_module::teardown::Member) {}
}

/// A module's resources: the base and what CSWSModule's constructor adds.
pub fn module_resources(game: &Path, name: &str) -> Result<ResMan, String> {
    let mut resman = base_resources(game)?;
    construct_module(&mut resman, game, name, &mut ObjectIds::default(), [0, 0])?;
    Ok(resman)
}

/// over tsl-sim: the area made (CSWSArea's constructor's id: the next for a fresh
/// module, the saved one for a saved state) and loaded by tsl-sim's `load_area`.
struct SimAreaStep<'s, 'b> {
    server: &'s mut Server,
    saved: u32,
    area_id: u32,
    resref: String,
    are: Option<&'b [u8]>,
    git: Option<&'b [u8]>,
    made: u32,
    result: Result<(), String>,
}

impl area::NewArea for SimAreaStep<'_, '_> {
    fn set_are_resref(&mut self, _: &str, _: u32) {}
    fn add_object(&mut self) -> u32 {
        self.made = self.server.ids.allocate(false).0;
        self.made
    }
    fn add_object_at(&mut self, id: u32) {
        self.server.ids.register(ObjectId(id));
        self.made = id;
    }
    fn world_time(&mut self) -> [u32; 2] {
        self.server.clock.world_time().map_or([0, 0], |(d, t)| [d, t])
    }
}

impl area::LoadAreaStep for SimAreaStep<'_, '_> {
    fn is_save_game(&mut self) -> u32 {
        self.saved
    }
    fn area_id(&mut self) -> u32 {
        self.area_id
    }
    fn set_area_id(&mut self, _: u32) {}
    fn area_resref(&mut self) -> String {
        self.resref.clone()
    }
    fn load_area(&mut self, from_save: u32) -> bool {
        let (name, id, are, git) = (self.resref.clone(), ObjectId(self.made), self.are, self.git);
        self.result = self.server.load_area(&name, id, are, git, from_save != 0);
        self.result.is_ok()
    }
    fn fail(&mut self, _: bool) {}
    fn advance(&mut self, _: u32) {}
}

/// for `server`'s module: the area `resref` (from its.are and.git), a fresh one
/// (`saved_id` None: the next id) or a saved state's (its id).
pub fn load_area_step(server: &mut Server, resref: &str, saved_id: Option<u32>, are: Option<&[u8]>, git: Option<&[u8]>) -> Result<(), String> {
    let mut h = SimAreaStep { server, saved: saved_id.is_some() as u32, area_id: saved_id.unwrap_or(0), resref: resref.to_string(), are, git, made: 0, result: Ok(()) };
    area::load_area_step(&mut h, 0);
    h.result
}

/// modulesave.2da's includeinsave for `module` (IncludeModuleInSave).
pub fn include_in_save(resman: &ResMan, module: &str) -> bool {
    let value = resman
        .read("modulesave", tsl_formats::ResType(2017))
        .ok()
        .flatten()
        .and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok())
        .and_then(|t| {
            let row = t.row_labels.iter().position(|r| r.eq_ignore_ascii_case(module))?;
            t.get(row, "includeinsave").and_then(|v| v.trim().parse::<i32>().ok())
        });
    save::include_module_in_save(value)
}

/// over tsl-sim, leaving a module: the state GAMEINPROGRESS would get is kept in
/// memory (`Server::visited`) when modulesave.2da includes the module. SaveGIT leaves the party
/// out (its third argument): the party's creatures leave the area first.
struct SimSave<'s> {
    server: &'s mut Server,
    party: &'s [u32],
    open: bool,
}

impl save::ModuleSave for SimSave<'_> {
    fn module(&mut self) -> Option<String> {
        Some(module::resource_name(&self.server.module.name))
    }
    fn include(&mut self, name: &str) -> bool {
        include_in_save(&self.server.resman, name)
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
    fn save_factions(&mut self) {}
    fn has_archive(&mut self) -> bool {
        self.open
    }
    fn save_git(&mut self) {
        for &id in self.party {
            self.server.leave_area(id);
        }
    }
    fn load_bar(&mut self, _: u32) {}
    fn is_nwm(&mut self) -> bool {
        false
    }
    fn save_are(&mut self) {}
    fn save_ifo(&mut self, _: &str) {}
    fn finish_archive(&mut self) {
        let name = self.server.module.name.to_ascii_lowercase();
        let stash = self.server.stash();
        self.server.visited.insert(name, Box::new(stash));
        self.open = false;
    }
}

/// UnloadModule over tsl-sim: the player (the party's leader) and the party's members out of
/// the area; the module deleted (its RemoveModuleResources over the resource manager); the
/// counters a new object array starts from; the event queue cleared; CURRENTGAME: emptied. What
/// the server keeps for the next module instead of taking down (the party table, its items, the
/// factions, the globals, the clock) is `Server::enter_module_at`'s.
struct SimUnload<'s> {
    server: &'s mut Server,
    party: &'s [u32],
    /// The leaving module's name: GetModule's module lives on until its deletion here, but
    /// state (`Server::stash`) took the server's `module` with it.
    module: String,
}

impl unload::Unload for SimUnload<'_> {
    type Player = u32;
    type Creature = u32;
    fn sound_paused_by_combat(&mut self) -> bool {
        false
    }
    fn resume_sound(&mut self) {}
    fn set_pause_state(&mut self, _: u32, _: u32) {}
    fn renew_list(&mut self, _: usize) {}
    fn players(&mut self) -> Vec<Option<u32>> {
        vec![self.party.first().copied()]
    }
    /// CObjectTableManager::RemovePlayer, then SendServerToPlayerModule_DumpPlayer's 3/8 (at
    /// ) to the server's client when client updates are on (client_update/mod.rs).
    fn remove_player(&mut self, _: u32) {
        crate::client_update::dump_player(self.server);
    }
    fn player_creature(&mut self, p: u32) -> Option<u32> {
        Some(p)
    }
    fn in_area(&mut self, c: u32) -> bool {
        self.server.area.as_ref().is_some_and(|a| a.objects.contains_key(&ObjectId(c)))
    }
    fn remove_from_area(&mut self, c: u32) {
        self.server.leave_area(c);
    }
    fn delete_creature(&mut self, _: u32, c: u32) {
        self.server.leave_area(c);
    }
    fn clear_player(&mut self, _: u32) {
        crate::client_update::clear_player(self.server);
    }
    fn clear_client_party(&mut self) {
        for &id in self.party.iter().skip(1) {
            self.server.leave_area(id);
        }
    }
    fn clear_party_items(&mut self) {}
    fn clear_custom_tokens(&mut self) {
        self.server.tokens.clear_custom();
    }
    fn delete_module(&mut self) -> bool {
        if self.module.is_empty() {
            return false;
        }
        // A module in an overlay folder was added whole (`construct_module`).
        if let Some(overlay) = tsl_resman::overlay_module(&self.module) {
            self.server.resman.remove(&overlay, Kind::Encapsulated);
            return true;
        }
        // The module's deleting destructor (~CSWSModule's lift).
        let name = module::resource_name(&self.module);
        tsl_module::teardown::destroy_module(&mut SimTeardown { resman: &mut self.server.resman, name });
        true
    }
    fn set_module_id(&mut self, _: u32) {}
    fn renew_factions(&mut self) {}
    fn renew_objects(&mut self) {
        self.server.ids = ObjectIds::default();
        // The creatures went with the old array, and their with them.
        crate::client_update::objects_renewed(self.server);
    }
    fn clear_event_queue(&mut self) {
        self.server.events = Default::default();
    }
    fn nuke_directory(&mut self, folder: &str) {
        self.server.resman.set_virtual_folder(folder.trim_end_matches(':'), Vec::new());
    }
}

/// Leaving `server`'s module as StartNewModule does: (the state kept when
/// modulesave.2da includes it), then UnloadModule. `party` is the party's creatures, the leader
/// first.
pub fn leave_module(server: &mut Server, party: &[u32]) {
    // The module UnloadModule deletes is the one the save step kept the state of: its name is
    // read before the state goes into `Server::visited`.
    let module = server.module.name.to_ascii_lowercase();
    let mut s = SimSave { server: &mut *server, party, open: false };
    save::save_module_state(&mut s);
    let mut u = SimUnload { server, party, module };
    unload::unload_module(&mut u);
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

    /// The constructor's tables on the base and the module deletion's taking them off again: the
    /// manager as it began; the ids the constructor and the step take as the game's (the module
    /// 0, its area 1).
    #[test]
    fn a_module_comes_and_goes_on_the_base() {
        let game = Path::new(GAME);
        if !game.join("modules").join("203tel.rim").is_file() && !game.join("modules").join("203tel.mod").is_file() {
            return;
        }
        let mut resman = base_resources(game).unwrap();
        let names = |r: &ResMan| -> Vec<String> { [Kind::Directory, Kind::Encapsulated, Kind::Image].iter().flat_map(|&k| r.sources(k).iter().map(|s| s.name.clone()).collect::<Vec<_>>()).collect() };
        let before = names(&resman);
        let mut ids = ObjectIds::default();
        let m = construct_module(&mut resman, game, "203TEL", &mut ids, [0, 0]).unwrap();
        assert_eq!(m.id, 0);
        assert_eq!(m.resource_name, "CURRENTGAME:203tel");
        assert!(resman.read("module", tsl_formats::ResType(2014)).unwrap().is_some());
        assert_eq!(ids.allocate(false).0, 1, "the area takes the next id");
        let added: Vec<String> = names(&resman).into_iter().filter(|n| !before.contains(n)).collect();
        eprintln!("203tel's constructor added {added:?}");
        assert!(added.iter().any(|n| n.eq_ignore_ascii_case("MODULES:203tel")), "{added:?}");
        let mut res = SimResources::new(&mut resman);
        tsl_module::resources::remove_module_resources(&mut res, &m.resource_name);
        resman.set_virtual_folder("CURRENTGAME", Vec::new());
        assert_eq!(names(&resman), before);
    }

    /// Every registered source, in its list's order.
    fn sources(r: &ResMan) -> Vec<String> {
        [Kind::KeyFile, Kind::Directory, Kind::Encapsulated, Kind::Image].iter().flat_map(|&k| r.sources(k).iter().map(move |s| format!("{k:?} {}", s.name))).collect()
    }

    /// Leaving a module takes its tables off again (UnloadModule's module deletion), included
    /// in the save or not: entering a module leaves the base and that module's tables alone
    /// in the order a fresh load has them. The save factory's tours pinned it: 401DXN (a.rim
    /// module, its CURRENTGAME: image searched before a.mod) stayed registered, so 501OND and
    /// every module after it read 401DXN's module.ifo and area. 950COR isn't in
    /// modulesave.2da; 001EBO entered from itself is the tours' first warp.
    #[test]
    fn leaving_a_module_takes_its_tables_off() {
        let game = Path::new(GAME);
        let save = std::env::var_os("TSL_TEST_SAVES").map(std::path::PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }.into()).join("001EBO");
        if !game.join("modules").is_dir() || !save.is_dir() {
            eprintln!("no install or test save; skipped");
            return;
        }
        let mut server = Server::load_save(game, &save).unwrap();
        assert_eq!(sources(&server.resman), sources(&module_resources(game, "001ebo").unwrap()));
        for module in ["001EBO", "401DXN", "501OND", "950COR", "201TEL"] {
            server.enter_module(&save, module).unwrap();
            let fresh = module_resources(game, module).unwrap();
            assert_eq!(sources(&server.resman), sources(&fresh), "after entering {module}");
            assert!(server.module.entry_area.eq_ignore_ascii_case(module), "{module}'s module.ifo: entry area {}", server.module.entry_area);
            assert_eq!(server.area_header.id, ObjectId(server.area_id()));
        }
        assert!(!include_in_save(&server.resman, "950cor") && include_in_save(&server.resman, "401dxn"));
    }
}
