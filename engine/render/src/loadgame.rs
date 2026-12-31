//! A saved game loaded in the middle of a `--play` session, and the game written back into a
//! slot ("Save and load (wave 4)"): what the save and load screen asks for, done
//! as `redemption --save DIR --play --scripts` does at its start. `Session` holds what the running
//! game stands on: the save it was loaded from (the base of the next save's files: the other
//! modules' states, the party, the globals), the module the viewer is in and the player a
//! transition takes along.

use std::path::{Path, PathBuf};

use tsl_formats::save::Save;
use tsl_render::area::Area;
use tsl_render::overlay::SaveRequest;
use tsl_render::player::{Arrival, World};
use tsl_render::resources::Resources;
use tsl_render::scene::Scene;
use tsl_render::window::Play;

use crate::play_ui::PlayUi;
use crate::{Spawn, camera_fov, ini_camera, load_save_objects, play, savegame};

pub struct Session {
    pub game: PathBuf,
    pub pack: String,
    pub size: (u32, u32),
    /// The saves folder the screens list and write into (`--saves`).
    pub saves: PathBuf,
    /// The ini the options screens write (`--ini`).
    pub ini: Option<PathBuf>,
    /// The save the running game was loaded from; none for a game never saved (a new game, a
    /// module from its templates), whose first save is written from its simulation alone.
    pub source: Option<PathBuf>,
    /// The module the viewer is in (lowercase).
    pub module: String,
    /// The player and its party, whom a transition takes to the next module.
    pub traveller: Spawn,
}

/// A save loaded: the scene and --play's state, and the HUD and menus over its simulation.
pub struct Opened {
    pub arrival: Arrival,
    pub ui: PlayUi,
    pub module: String,
}

impl Session {
    /// The slot folder `dir` loaded as `--save DIR --play --scripts` loads a save: the module's
    /// area and the save's objects, the player where it stood and facing its way, the party, the
    /// follow camera, and the simulation for the save. The session now stands on it.
    pub fn open(&mut self, dir: &Path) -> Result<Opened, String> {
        // the game's load path first (load_host.rs): a slot of the saves folder goes through the Load button
        // which stages it under the session's
        // directory and decides what is loaded: the slot, or for a PCAUTOSAVE the AUTOSAVE folder's module start.
        let decided = match crate::load_host::take_quick(dir) {
            Some(d) => Some(d),
            None => crate::load_host::screen_load(&self.saves, dir, &crate::load_host::staging_dir()).map(|h| h.decided),
        };
        let autosave_dir;
        let dir = match &decided {
            Some(d) if d.start_module.is_some() => {
                autosave_dir = self.saves.join(String::from_utf8_lossy(&tsl_render::load_flow::folder_name(1, tsl_render::load_flow::AUTOSAVE_TAIL)).as_ref());
                autosave_dir.as_path()
            }
            Some(d) if d.load.is_some() => dir,
            Some(_) => return Err("the Load button loads nothing for this slot (a REBOOTAUTOSAVE)".into()),
            None => dir,
        };
        let save = Save::open(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let info = save.info.as_ref().ok_or("the save has no savenfo.res")?;
        let module = info.last_module.to_ascii_lowercase();
        // An autosave is loaded through pifo.ifo as a
        // module start; its parameters are read and said. The start itself is the load of any
        // folder here (the player where the save has it, not at STARTWAYPOINT).
        if info.autosave
            && let Some(params) = info.autosave_params.as_ref()
        {
            println!("load: {}", crate::saveslots::AutosaveParams::from_struct(params).describe(&module));
        }
        let mut res = Resources::new(&self.game, Some(&module), &self.pack).map_err(|e| e.to_string())?;
        res.mount_save(&save);
        let has_saved_module = save.current_module().ok().flatten().is_some();
        let load_templates = decided.as_ref().is_some_and(|d| d.start_module.is_some()) || !has_saved_module;
        let mut area = Area::load(&mut res, &module, load_templates).map_err(|e| e.to_string())?;
        let mut spawn = match &decided {
            // : the module started from its own objects (SAVEGAME.sav holds no state for it), the player
            // from pifo.ifo as copied it to TEMP:pifo.
            Some(d) if d.start_module.is_some() => {
                let staged = crate::load_host::staging_dir().join("temp").join("pifo.ifo");
                let pifo = std::fs::read(&staged).or_else(|_| std::fs::read(dir.join("pifo.ifo"))).map_err(|e| format!("pifo.ifo: {e}"))?;
                println!("load: the module started from its own objects, the player from pifo.ifo");
                start_objects(&mut res, &mut area, &save, &pifo)?.ok_or("pifo.ifo holds no player (Mod_PlayerList)")?
            }
            _ => load_save_objects(&mut res, &mut area, &save)?.ok_or("the save holds no player (module.ifo's Mod_PlayerList)")?,
        };
        // An autosave's move-to waypoint: the player starts there, facing its way
        // without one (or "*") the player is where the save has it (pifo.ifo's).
        if let Some(waypoint) = decided.as_ref().and_then(|d| d.waypoint.as_deref()).filter(|w| !w.is_empty()) {
            let found = area.sim.as_ref().and_then(|sim| {
                sim.things().find_map(|t| match t {
                    tsl_sim::area::Thing::Waypoint(w) if w.object.tag.eq_ignore_ascii_case(waypoint.as_bytes()) => Some((w.object.position(), w.object.orientation())),
                    _ => None,
                })
            });
            match found {
                Some((at, facing)) => {
                    spawn.spot = (at, [facing[0], facing[1]]);
                    println!("load: the player starts at waypoint {waypoint} ({:.3},{:.3},{:.3})", at[0], at[1], at[2]);
                }
                None => println!("load: no waypoint {waypoint} in {module}: the player where the save has it"),
            }
        }
        // Rescue a loaded player trapped inside a placeable or closed door (e.g. an autosave
        // captured inside 101per's kolto tank before the OnEnter wakeup cutscene moved the PC).
        if let Some(sim) = area.sim.as_ref() {
            let p = spawn.spot.0;
            let clear = tsl_walkmesh::no_non_walk_polys_detailed(
                sim,
                p,
                p,
                p[2] + 0.1,
                p[2] + 1.6,
                0.35,
                &[],
                None,
                false,
            )
            .map(|(ok, _)| ok)
            .unwrap_or(true);
            if !clear {
                let walker = tsl_walkmesh::Walker::new(tsl_render::player::PLAYER_ID, 0.35, 0.35, 1.7);
                if let Ok(Some(safe)) = sim.compute_safe_location(p, 6.0, &walker, true) {
                    println!(
                        "load: rescued player from obstructed spot ({:.3},{:.3},{:.3}) -> safe walkable ({:.3},{:.3},{:.3})",
                        p[0], p[1], p[2], safe[0], safe[1], safe[2]
                    );
                    spawn.spot.0 = safe;
                    if let Some(idx) = spawn.object
                        && let Some(obj) = area.objects.get_mut(idx)
                    {
                        obj.position = safe;
                    }
                }
            }
        }
        if let Some(d) = &decided
            && d.start_module.is_some()
        {
            let movies: Vec<&str> = d.movies.iter().map(String::as_str).filter(|m| !m.is_empty()).collect();
            let mut bar = d.bar.clone();
            bar.dedup();
            println!("load: the autosave's start: movies [{}], load music {:?}, the bar {bar:?}", movies.join(", "), d.music.as_deref().unwrap_or(""));
        }
        // --client messages: what a 5/1 carries is the new simulation's render client's to draw (PlayUi::new below
        // makes a new PlaySim, so a new link and RenderClient, and its first frame holds the load).
        if crate::playsim::messages() {
            println!("{}", area.leave_out_sent().line(&module));
            spawn.object = None;
        }
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play: Play = play(&mut res, &mut area, &mut scene, spawn.clone(), ini_camera(&self.game))?;
        // The subareas the player starts in (no events: a load, not an arrival).
        let pos = play.player.pos;
        if let World::Sim(sim) = &mut play.world {
            play.travel.arrive(sim, pos, false, 0.0);
        }
        scene.shadow_focus = play.instance;
        for w in &area.warnings {
            eprintln!("warning: {w}");
        }
        let fov = camera_fov(&mut res, area.lighting.camera_style);
        // A transition autosave's module start has no state of its module in SAVEGAME.sav: the simulation starts
        // the module from its templates (the save's globals and party table are not carried into it yet).
        let sim_save = if decided.as_ref().is_some_and(|d| d.start_module.is_some()) { None } else { Some(dir) };
        let mut ui = PlayUi::new(&self.game, sim_save, &module, &scene, &play, None, self.size, fov)?;
        // --client messages: the new simulation's client is given the area before the load is shown (playsim.rs
        // `load_hold`; nothing happens under match).
        ui.sim.load_hold(&mut scene, Some(&mut play));
        ui.set_saves(&self.saves);
        ui.set_ini(&self.game, self.ini.as_deref());
        let title = format!("Project Redemption — {module} ({})", area.name);
        println!(
            "load: {} in {module} ({}): the player at {:.3},{:.3},{:.3} facing {:.1} degrees",
            dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            area.name,
            pos.x,
            pos.y,
            pos.z,
            play.player.facing.to_degrees()
        );
        self.source = Some(dir.to_path_buf());
        self.module = module.clone();
        self.traveller = spawn;
        // The viewer reads the slot itself (and pifo.ifo is read): the staged copy is not kept past the load.
        if decided.is_some() {
            let _ = std::fs::remove_dir_all(crate::load_host::staging_dir());
        }
        Ok(Opened { arrival: Arrival { scene, play, title, fov }, ui, module })
    }

    /// The game written into the slot `request.folder` of the saves folder: savenfo.res with the
    /// request's fields, PARTYTABLE.res, GLOBALVARS.res, SAVEGAME.sav as `savegame::write`,
    /// and `screen` as Screen.tga.
    pub fn save(&mut self, request: &SaveRequest, play: &Play, server: Option<&tsl_sim::server::Server>, screen: Vec<u8>) -> Result<String, String> {
        let out = self.saves.join(&request.folder);
        let res = savegame::write(&self.game, self.source.as_deref(), &out, play, server, Some(&self.module), Some((request, screen)), savegame::NAME);
        let is_autosave = request.number == crate::saveslots::AUTOSAVE
            && request.folder.eq_ignore_ascii_case(&crate::saveslots::game_folder(crate::saveslots::AUTOSAVE));
        let is_hot_reload = tsl_render::hot_reload::is_hot_reload_slot(request.number, &request.folder);
        if res.is_ok() && ((!is_autosave && !is_hot_reload) || self.source.is_none()) {
            self.source = Some(out);
        }
        res
    }
}

/// A transition autosave's module start: the player of pifo.ifo (Mod_PlayerList's first) and the save's party
/// (PARTYTABLE's members, from SAVEGAME.sav's availnpc) added to the module's own objects, as load_save_objects adds
/// a save's.
fn start_objects(res: &mut Resources, area: &mut Area, save: &Save, pifo: &[u8]) -> Result<Option<Spawn>, String> {
    use tsl_formats::ResType;
    use tsl_world::gff::{File, Reader};
    let Some(ifo) = File::new(pifo) else { return Err("pifo.ifo isn't a GFF".into()) };
    let mut ids = tsl_world::ObjectIds::from_ifo(&ifo, 0);
    let rules = tsl_render::area::world_rules(res);
    let Some(pc) = ifo.list(0, b"Mod_PlayerList").and_then(|list| ifo.list_element(&list, 0)) else { return Ok(None) };
    let (c, _) = tsl_world::git::load_saved_creature(&ifo, pc, &mut ids, &res.resman, &tsl_world::NoTalk, &rules);
    let object = area.objects.len();
    area.add_creature(res, &c);
    let [x, y, _] = c.object.orientation();
    let mut player = Spawn { spot: (c.object.position(), [x, y]), appearance: Some(c.stats.appearance_type as usize), object: (area.objects.len() > object).then_some(object), creature: Some(c.clone()), party: Vec::new() };
    if let (Some(party), Some(game)) = (&save.party, &save.game) {
        for member in &party.members {
            let Some(entry) = game.archive.find(&format!("availnpc{}", member.npc), ResType(2027)) else { continue };
            let utc = game.archive.read(entry).map_err(|e| e.to_string())?.to_vec();
            if let Some(f) = File::new(&utc) {
                let (m, _) = tsl_world::git::load_saved_creature(&f, 0, &mut ids, &res.resman, &tsl_world::NoTalk, &rules);
                area.add_creature(res, &m);
                player.party.push(m);
            }
        }
    }
    Ok(Some(player))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;
    use tsl_render::overlay::{Overlay, Request};

    const SAVE: &str = "__REDEMPTION_TEST_SAVES__/201TEL";

    /// The save screen's round trip over 201TEL, in process: the game loaded, the player walked
    /// the options screen's Save Game used (a new slot, the name typed), the slot written
    /// (savenfo.res's fields, Screen.tga) and loaded again with the player where it stood and
    /// facing the same way. The real binary does the same headless: redemption --save <test-saves>
    /// --saves DIR --play --scripts --drive "w:1.5,where,save=NAME:0,w:1.5,load=SLOT:0,where".
    #[test]
    fn a_slot_written_by_the_save_screen_loads_with_the_player_where_it_stood() {
        let Some(game) = tsl_render::steam_install() else { return };
        let source = Path::new(SAVE);
        if !source.is_dir() {
            return;
        }
        let saves = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target").join("saveload-tests").join("roundtrip");
        let _ = std::fs::remove_dir_all(&saves);
        // A numbered slot already there, so the new one is 4 ("Game3"), not the memorial 2 ("Game1").
        let seed = saves.join("000003 - Game2");
        std::fs::create_dir_all(&seed).unwrap();
        std::fs::copy(source.join("savenfo.res"), seed.join("savenfo.res")).unwrap();
        std::fs::write(seed.join("SAVEGAME.sav"), b"stub").unwrap();
        let stand_in = Spawn { spot: ([0.0; 3], [1.0, 0.0]), appearance: None, object: None, creature: None, party: Vec::new() };
        let mut session = Session { game, pack: tsl_render::resources::DEFAULT_TEXTURE_PACK.to_string(), size: (1280, 720), saves: saves.clone(), ini: None, source: Some(source.to_path_buf()), module: "201tel".into(), traveller: stand_in };
        let mut a = session.open(source).expect("the save loads");
        let started = a.arrival.play.player.pos;
        // Walk forward for 1.5 s as `w:1.5` does.
        for _ in 0..45 {
            a.arrival.play.frame(&mut a.arrival.scene, Vec2::new(0.0, 1.0), false, 1.0 / 30.0, true, a.ui.sim.runner.server.area.as_ref());
        }
        let (pos, facing) = (a.arrival.play.player.pos, a.arrival.play.player.facing);
        assert!(pos.distance(started) > 1.0, "the player walked ({started} to {pos})");
        a.ui.drive_save("new", "Round trip").expect("the screen saves");
        let Some(Request::Save(request)) = a.ui.request() else { panic!("the screen asked for no save") };
        assert_eq!((request.folder.as_str(), request.number, request.name.as_str()), ("000004 - Game3", 4, "Round trip"));
        assert_eq!(request.area_name, "Citadel Station - Dock Module");
        assert_eq!(request.portraits, ["po_pfhc06", "po_patton", "po_pmira"], "the party's portraits, the leader first, as 201TEL's own savenfo.res has them");
        let tga = tsl_render::snapshot::screen_tga(&vec![90u8; 64 * 64 * 4], 64, 64);
        let line = session.save(&request, &a.arrival.play, a.ui.server(), tga).expect("written");
        assert!(line.contains("000004 - Game3"), "{line}");
        // The slot's files and what the load screen reads of them.
        let slot = saves.join("000004 - Game3");
        for f in ["savenfo.res", "SAVEGAME.sav", "PARTYTABLE.res", "GLOBALVARS.res", "Screen.tga"] {
            assert!(slot.join(f).is_file(), "{f} is in the slot");
        }
        let entry = crate::saveslots::Slot::load(&slot);
        assert_eq!((entry.number, entry.save_number, entry.name.as_str()), (4, 4, "Round trip"));
        assert_eq!(entry.area, "Citadel Station - Dock Module");
        assert_eq!(entry.last_module.to_ascii_lowercase(), "201tel");
        assert_eq!(entry.portraits, ["po_pfhc06", "po_patton", "po_pmira"].map(String::from));
        assert!(entry.played >= 872_311 && entry.played < 872_400, "the play time carries on from the save's: {}", entry.played);
        assert!(entry.timestamp > 134_367_230_315_830_000, "dated now (local time): {}", entry.timestamp);
        assert!(entry.is_shown());
        let screen = std::fs::read(slot.join("Screen.tga")).unwrap();
        assert_eq!((screen.len(), &screen[..3]), (196_626, &[0u8, 0, 2][..]), "a 256 x 256 24-bit TGA, as the install's saves have");
        // Loaded again: the player where it stood and facing the same way.
        let b = session.open(&slot).expect("the slot loads");
        let (pos2, facing2) = (b.arrival.play.player.pos, b.arrival.play.player.facing);
        assert!(pos.distance(pos2) < 1e-3, "position {pos} then {pos2}");
        let turn = (facing - facing2).rem_euclid(std::f32::consts::TAU);
        assert!(turn.min(std::f32::consts::TAU - turn) < 1e-3, "facing {facing} then {facing2}");
        assert_eq!(b.module, "201tel");
        let _ = std::fs::remove_dir_all(&saves);
        let _ = std::fs::remove_dir_all(crate::load_host::staging_dir());
    }

    /// A transition autosave (PCAUTOSAVE, written by the game's DoPCAutosave) loaded from the save screen goes the
    /// game's way: bit-4 branch, then over `SAVES:000001 - AUTOSAVE` (a temp copy of a
    /// test save, its savenfo.res given a STARTWAYPOINT of the module and two movies): the bar 0, 5, 10.. 20 (the
    /// unpack's progress), 25.. 50, 10; SAVEGAME.sav unpacked into GAMEINPROGRESS: and pifo copied to TEMP: under the
    /// session's directory (nothing written into the saves folder); the waypoint, the movies, the load music and the
    /// module start decided; the player started at the waypoint.
    #[test]
    fn a_transition_autosave_loads_expected_way_at_its_waypoint() {
        let Some(game) = tsl_render::steam_install() else { return };
        let source = Path::new("__REDEMPTION_TEST_SAVES__/_autosave-before-1792259448");
        if !source.is_dir() {
            return;
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target").join("saveload-tests").join("autosave");
        let _ = std::fs::remove_dir_all(&root);
        let saves = root.join("saves");
        let slot = saves.join("000001 - AUTOSAVE");
        std::fs::create_dir_all(&slot).unwrap();
        for e in std::fs::read_dir(source).unwrap().flatten() {
            std::fs::copy(e.path(), slot.join(e.file_name())).unwrap();
        }
        // A waypoint of the save's module (devroom.mod's GIT) as its STARTWAYPOINT, and two movies.
        let module = game.join("modules").join("devroom.mod");
        let Ok(bytes) = std::fs::read(&module) else { return };
        let erf = tsl_formats::erf::Erf::parse(bytes).unwrap();
        let git = erf.entries.iter().find(|e| e.restype.extension() == Some("git")).map(|e| erf.read(e).unwrap()).expect("devroom's GIT");
        let git = tsl_formats::gff::Gff::parse(&git).unwrap();
        let Some(tsl_formats::gff::Value::List(waypoints)) = git.root.get("WaypointList") else { panic!("no waypoints") };
        let (tag, at) = waypoints
            .iter()
            .find_map(|w| match (w.get("Tag"), w.get("XPosition"), w.get("YPosition")) {
                (Some(tsl_formats::gff::Value::String(t)), Some(tsl_formats::gff::Value::Float(x)), Some(tsl_formats::gff::Value::Float(y))) if !t.is_empty() => Some((t.clone(), (*x, *y))),
                _ => None,
            })
            .expect("a tagged waypoint");
        let nfo_path = slot.join("savenfo.res");
        let mut nfo = tsl_formats::gff::Gff::parse(&std::fs::read(&nfo_path).unwrap()).unwrap();
        let Some(tsl_formats::gff::Value::Struct(params)) = nfo.root.get_mut("AUTOSAVEPARAMS") else { panic!("AUTOSAVEPARAMS") };
        params.set("STARTWAYPOINT", tsl_formats::gff::Value::String(tag.clone()));
        params.set("MOVIE1", tsl_formats::gff::Value::String("ObsidianEnt".into()));
        params.set("MOVIE3", tsl_formats::gff::Value::String("leclogo".into()));
        std::fs::write(&nfo_path, nfo.write()).unwrap();
        let before: Vec<_> = std::fs::read_dir(&slot).unwrap().flatten().map(|e| (e.file_name(), e.metadata().unwrap().len())).collect();
        let staging = root.join("staging");
        let h = crate::load_host::screen_load(&saves, &slot, &staging).expect("a slot of the saves folder");
        let d = &h.decided;
        assert_eq!(d.start_module.as_deref(), Some("devroom"));
        assert_eq!(d.waypoint.as_deref(), Some(tag.as_str()));
        assert_eq!(d.movies, ["ObsidianEnt", "", "leclogo", "", "", ""]);
        assert_eq!(d.music.as_deref(), Some("MUS_MAIN"));
        assert_eq!(d.time, Some([0, 9, 12, 22, 1, 46, 656]));
        assert_eq!((d.paused_day, d.paused_time), (Some(235), Some(2_746_656)));
        assert_eq!(&d.bar[..3], [0, 5, 10], "0, then 5 and 10");
        assert!(d.bar[3..].starts_with(&[10]) && d.bar.ends_with(&[20, 0x19, 0x1e, 0x23, 0x28, 0x2d, 0x32, 10]), "the unpack's progress 10 .. 20, then 25 .. 50 and 10: {:?}", d.bar);
        assert!(d.staged);
        assert!(staging.join("gameinprogress").read_dir().unwrap().count() > 1, "SAVEGAME.sav unpacked");
        assert!(staging.join("temp").join("pifo.ifo").is_file(), "TEMP:pifo");
        let after: Vec<_> = std::fs::read_dir(&slot).unwrap().flatten().map(|e| (e.file_name(), e.metadata().unwrap().len())).collect();
        assert_eq!(before, after, "nothing written into the save's folder");
        // The session's load: the module the autosave starts, the player at the waypoint.
        let stand_in = Spawn { spot: ([0.0; 3], [1.0, 0.0]), appearance: None, object: None, creature: None, party: Vec::new() };
        let mut session = Session { game, pack: tsl_render::resources::DEFAULT_TEXTURE_PACK.to_string(), size: (1280, 720), saves: saves.clone(), ini: None, source: None, module: String::new(), traveller: stand_in };
        let opened = session.open(&slot).expect("the autosave loads");
        assert_eq!(opened.module, "devroom");
        let pos = opened.arrival.play.player.pos;
        assert!((pos.x - at.0).abs() < 1e-3 && (pos.y - at.1).abs() < 1e-3, "the player at {tag} ({at:?}): {pos}");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(crate::load_host::staging_dir());
    }

    /// A save after a transition isn't written: the save it came from holds the old module's
    /// state, and the player's new position would be put into it.
    #[test]
    fn a_save_in_another_module_than_the_saves_is_refused() {
        let Some(game) = tsl_render::steam_install() else { return };
        let source = Path::new(SAVE);
        if !source.is_dir() {
            return;
        }
        let stand_in = Spawn { spot: ([0.0; 3], [1.0, 0.0]), appearance: None, object: None, creature: None, party: Vec::new() };
        let saves = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target").join("saveload-tests").join("refused");
        let mut session = Session { game, pack: tsl_render::resources::DEFAULT_TEXTURE_PACK.to_string(), size: (1280, 720), ini: None, saves, source: Some(source.to_path_buf()), module: "201tel".into(), traveller: stand_in };
        let a = session.open(source).expect("loads");
        session.module = "202tel".into();
        let request = tsl_render::overlay::SaveRequest { folder: "000004 - Game3".into(), number: 4, name: "x".into(), ..Default::default() };
        let err = session.save(&request, &a.arrival.play, None, Vec::new()).expect_err("refused");
        assert!(err.contains("202tel") && err.contains("transition"), "{err}");
    }
}
