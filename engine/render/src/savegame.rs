//! The game saved off --play: F4 into `--save-to DIR` (a quicksave written over
//! each time), and the save screen's slots in the `--saves` folder. The save redemption was
//! started from (or the slot last loaded) is loaded again into tsl-world (its party, globals
//! inventory and the other modules' states as they were), and the current module's state takes
//! what --play simulated: the player where it stands and faces, and the doors' states (E opens
//! and closes them). Everything is then written as the game's save path writes it; a slot of the
//! save screen also gets savenfo.res's fields from the game's state (AREANAME, the party's
//! portraits, TIMEPLAYED, CHEATUSED) and the scene's Screen.tga.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tsl_render::overlay::SaveRequest;
use tsl_render::player::World;
use tsl_render::window::Play;
use tsl_sim::Thing;
use tsl_sim::server::Server;
use tsl_world::save::env::{GameEnv, WriteOptions};
use tsl_world::save::game::Nfo;

/// The save's name on the load screen for F4 into `--save-to`.
pub const NAME: &str = "redemption";

static GAME_ENV_CACHE: Mutex<Option<(PathBuf, GameEnv)>> = Mutex::new(None);

/// Runs `f` with a cached `GameEnv` (`chitin.key`, `override/`, `.2da`, `dialog.tlk`) keyed by
/// canonical install path so repeated manual saves, quicksaves, and transition autosaves pay
/// 0 ms instead of ~45 ms re-parsing install tables every time.
fn with_cached_game_env<R>(game: &Path, f: impl FnOnce(&GameEnv, f64) -> Result<R, String>) -> Result<R, String> {
    let t_env = std::time::Instant::now();
    let key = std::fs::canonicalize(game).unwrap_or_else(|_| game.to_path_buf());
    let mut guard = GAME_ENV_CACHE.lock().map_err(|_| "save game env cache lock poisoned".to_string())?;
    let hit = guard.as_ref().is_some_and(|(cached_path, _)| cached_path == &key);
    if !hit {
        *guard = Some((key, GameEnv::open(game)?));
    }
    let env_open_ms = t_env.elapsed().as_secs_f64() * 1000.0;
    let (_, env) = guard.as_ref().expect("game env cached");
    f(env, env_open_ms)
}

/// The game as --play has it, saved into `out` (written over: F4 is a quicksave). Returns a
/// line saying what was written.
pub fn quicksave(game: &Path, save_dir: &Path, out: &Path, play: &Play, server: Option<&Server>) -> Result<String, String> {
    write(game, Some(save_dir), out, play, server, None, None, NAME)
}

/// The game as --play has it, written into the folder `out` over what the save in `save_dir`
/// holds. `module` is the module the viewer is in: a different one than the save's current one
/// isn't written (the player's transitions aren't saved yet). `slot` is a save screen slot's
/// request and the screenshot's TGA bytes; `name` the save's name where there is no request.
///
/// Without `save_dir` (a game that was never saved: a new game, a module from its templates) the
/// simulation is the whole game: the base is `GameEnv::new_game`'s (an empty GAMEINPROGRESS, the
/// global table globalcat.2da builds, cleared party table), the simulation writes
/// every module state, the party and the tables over it, and savenfo.res gets every field from the
/// save's steps.
#[allow(clippy::too_many_arguments)]
pub fn write(game: &Path, save_dir: Option<&Path>, out: &Path, play: &Play, server: Option<&Server>, module: Option<&str>, slot: Option<(&SaveRequest, Vec<u8>)>, name: &str) -> Result<String, String> {
    let t_total = std::time::Instant::now();
    with_cached_game_env(game, |env, env_open_ms| {
    let t_load = std::time::Instant::now();
    let mut saved = match save_dir {
        Some(dir) => env.load(dir)?,
        None => {
            let server = server.ok_or("a game never saved is written from its simulation (--scripts), and there is none")?;
            let pc_name = server.party.table.as_ref().map(|t| t.pc_name.clone()).unwrap_or_default();
            println!("save: no save to start from: the first save of this game, its base the new game's; LASTMODULE {}, PCNAME {pc_name:?}", server.module.name.to_ascii_lowercase());
            env.new_game()
        }
    };
    let load_base_ms = t_load.elapsed().as_secs_f64() * 1000.0;
    // The simulation writes the whole game: the module's objects, the clock, the party, the
    // globals and the journal, and the modules left earlier (tsl-sim's save.rs).
    let t_sim = std::time::Instant::now();
    let mut sim_line = String::new();
    if let Some(server) = server {
        let played = slot.as_ref().map(|(r, _)| r.played);
        let r = server.save_game(&mut saved, &env.res, &env.talk, played)?;
        sim_line = format!(
            ", from the simulation: {} creatures {} items {} doors {} triggers {} encounters {} waypoints {} sounds {} placeables {} stores {} areas of effect, {} left modules {:?}, {} globals, {} journal entries, {} members, {} party items",
            r.objects[0], r.objects[1], r.objects[2], r.objects[3], r.objects[4], r.objects[5], r.objects[6], r.objects[7], r.objects[8], r.objects[9], r.left.len(), r.left, r.globals, r.journal, r.members, r.items
        );
        if r.repute {
            sim_line.push_str(", repute.fac from the simulation's factions");
        }
        if r.pc_file {
            sim_line.push_str(", pc.utc (GAMEINPROGRESS:PC, the player's own character SwitchPlayerCharacter wrote) from the simulation");
        }
        for why in &r.skipped {
            eprintln!("save: skipped {why}");
        }
    }
    let sim_save_ms = t_sim.elapsed().as_secs_f64() * 1000.0;
    let state = saved.module.as_mut().ok_or("the save holds no state for its module (nothing to save the player into)")?;
    if server.is_none()
        && let Some(m) = module
        && !m.eq_ignore_ascii_case(&state.name)
    {
        return Err(format!("the game is in {m} but the save it came from is in {}: saving after a transition isn't modelled yet", state.name));
    }
    // The player: Mod_PlayerList's first creature, where the controller has it.
    let (_, _, pc) = state.players.first_mut().ok_or("module.ifo has no player (Mod_PlayerList)")?;
    // The walker is the creature the simulation's player controls (control_follows_party.rs): when that is a
    // member (Tab, a party button, SetPartyLeader), its spot is not the player character's, whose own the
    // simulation has just written.
    let walker_is_pc = server.is_none_or(|s| s.party.controlled_creature() == pc.object.id.0);
    let p = play.player.pos;
    if walker_is_pc {
        pc.object.set_position([p.x, p.y, p.z].map(f32::to_bits), false);
        let (sin, cos) = play.player.facing.sin_cos();
        pc.object.set_orientation([cos, sin, 0.0].map(f32::to_bits));
    }
    // Without a server simulation: the doors as --play's area holds them (their open states).
    let mut doors = 0;
    if server.is_some() {
        doors = state.git.doors.len();
    } else if let World::Sim(sim) = &play.world {
        for thing in sim.things() {
            if let Thing::Door(d) = thing
                && let Some(door) = state.git.doors.iter_mut().find(|m| m.object.id == d.object.id)
            {
                door.open_state = d.open_state;
                door.current_open_state = d.current_open_state;
                doors += 1;
            }
        }
    }
    let module_name = state.name.clone();
    // For `IncludeInSave = 0` modules (`107per`, `421dxn`, `505ond`, `950cor`), `SAVEGAME.sav`
    // intentionally omits `<module>.sav`. Emit `pifo.ifo` carrying the live `Mod_PlayerList` so
    // reloading the save/autosave starts the module cleanly with the up-to-date player character.
    let pifo_bytes = (!env.include(&module_name)).then(|| state.write_ifo(&env.rules).1);
    let cheated = saved.info.value("CHEATUSED").unwrap_or(0) & 1;
    let mut options = WriteOptions { name: Some(name.as_bytes().to_vec()), overwrite: true, ..WriteOptions::default() };
    let mut what = String::new();
    // A game never saved has no savenfo.res to carry LASTMODULE and PCNAME from: the steps write
    // them from the game.
    let first = save_dir.is_none().then(|| (module_name.clone(), server.and_then(|s| s.party.table.as_ref()).map(|t| t.pc_name.chars().map(|c| c as u32 as u8).collect::<Vec<u8>>()).unwrap_or_default()));
    if let Some((last_module, pc_name)) = &first
        && slot.is_none()
    {
        options.nfo = Some(Nfo { last_module: last_module.clone().into_bytes(), pc_name: pc_name.clone(), name: name.as_bytes().to_vec(), ..Nfo::default() });
    }
    if let Some((request, screen)) = slot {
        options.name = Some(request.name.clone().into_bytes());
        options.number = Some(request.number);
        options.nfo = Some(Nfo {
            area_name: request.area_name.clone().into_bytes(),
            played: request.played,
            cheat: (cheated as u8) | request.cheat,
            name: request.name.clone().into_bytes(),
            number: request.number,
            portraits: request.portraits.clone(),
            last_module: first.as_ref().map(|f| f.0.clone().into_bytes()).unwrap_or_default(),
            pc_name: first.as_ref().map(|f| f.1.clone()).unwrap_or_default(),
            ..Nfo::default()
        });
        what = format!(", {} played, area {:?}, portraits {}, Screen.tga {} bytes", request.played, request.area_name, request.portraits.join(" "), screen.len());
        options.screen = Some(screen);
    }
    // A save screen's slot goes through the game's SaveGame (tsl-module's lift, tsl-world's
    // `GameEnv::save_game`): the folder named "%06d - %s" under the saves folder from the slot's
    // number and name, the disk checked, the slot made or its files of a known type removed (a
    // transition autosave's pifo.ifo among them), the screenshot, then the save's steps. Elsewhere
    // (F4 into `--save-to`) the steps alone write into the folder given.
    let t_write = std::time::Instant::now();
    let (files, members, sav_bytes) = match slot_target(out, options.nfo.as_ref().and(options.number)) {
        Some((saves, number, tail)) => {
            let done = env.save_game(&mut saved, &saves, number, &tail, &options)?;
            let sav_sz = done.files.iter().find(|(n, _)| n.eq_ignore_ascii_case("SAVEGAME.sav")).map_or(0, |(_, s)| *s);
            (done.files.len(), saved.members.len(), sav_sz)
        }
        None => {
            let written = env.write(&mut saved, out, &options)?;
            // A manual save over a folder keeps nothing of a transition autosave's pifo.ifo (the
            // game's CleanDirectory removes it first; here the folder is written over as it is).
            let stale = out.join("pifo.ifo");
            if options.nfo.is_some() && stale.exists() {
                let _ = std::fs::remove_file(&stale);
            }
            let sav_sz = written.files.iter().find(|(n, _)| n.eq_ignore_ascii_case("SAVEGAME.sav")).map_or(0, |(_, s)| *s);
            (written.files.len(), written.members, sav_sz)
        }
    };
    if let Some(pifo) = pifo_bytes {
        std::fs::write(out.join("pifo.ifo"), pifo).map_err(|e| format!("pifo.ifo: {e}"))?;
    }
    let write_disk_ms = t_write.elapsed().as_secs_f64() * 1000.0;
    let total_ms = t_total.elapsed().as_secs_f64() * 1000.0;
    let modules_count = saved.in_progress.iter().filter(|e| e.1 == tsl_world::save::game::restype::SAV).count() as u32;
    tsl_render::perf_telemetry::set_last_save_stage_timings(
        tsl_render::perf_telemetry::SaveTimingEvent {
            mode: String::new(),
            module: module_name.clone(),
            ok: true,
            screenshot_ms: 0.0,
            env_open_ms: env_open_ms as f32,
            load_base_ms: load_base_ms as f32,
            sim_save_ms: sim_save_ms as f32,
            write_disk_ms: write_disk_ms as f32,
            total_ms: total_ms as f32,
            sav_bytes: sav_bytes as u64,
            modules_count,
            files_count: files as u32,
        },
    );
    static LOG_SAVE_TIMING: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *LOG_SAVE_TIMING.get_or_init(|| std::env::var("PR_LOG_LOAD_TIMING").is_ok_and(|v| !v.is_empty() && v != "0")) {
        eprintln!(
            "[save-timing] module={module_name} env_open={env_open_ms:.1}ms load_base={load_base_ms:.1}ms sim_save={sim_save_ms:.1}ms write_disk={write_disk_ms:.1}ms total={total_ms:.1}ms sav_bytes={sav_bytes} modules={modules_count} entries={}",
            saved.in_progress.len(),
        );
    }
    Ok(format!(
        "saved to {} ({files} files; module {module_name} with the player at {:.3},{:.3},{:.3} facing {:.1} degrees, {doors} doors as simulated, {members} party members{what}{sim_line})",
        out.display(),
        p.x,
        p.y,
        p.z,
        play.player.facing.to_degrees(),
    ))
    })
}

/// A save screen's slot folder ("000004 - Game3" under the saves folder) as SaveGame's arguments:
/// the saves folder, the number and the name after " - " (the folder's own number when it has
/// one, else the request's).
fn slot_target(out: &Path, number: Option<u32>) -> Option<(std::path::PathBuf, i32, String)> {
    let number = number?;
    let folder = out.file_name()?.to_string_lossy().into_owned();
    let (head, tail) = folder.split_once(" - ")?;
    let n = head.parse::<i32>().unwrap_or(number as i32);
    Some((out.parent()?.to_path_buf(), n, tail.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slots_folder_is_savegames_arguments() {
        let saves = Path::new("k").join("saves");
        let out = saves.join("000004 - Game3");
        assert_eq!(slot_target(&out, Some(4)), Some((saves.clone(), 4, "Game3".to_string())));
        assert_eq!(slot_target(&saves.join("000000 - QUICKSAVE"), Some(0)).map(|t| (t.1, t.2)), Some((0, "QUICKSAVE".to_string())));
        assert_eq!(slot_target(&out, None), None, "F5 into --save-to: the steps alone");
        assert_eq!(slot_target(&Path::new("k").join("scratch"), Some(4)), None, "a folder that isn't a slot's");
    }
}
