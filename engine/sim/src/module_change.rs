//! StartNewModule's calls, in its order, and what the simulation does for each:
//!
//! The move itself (the module loaded whole, the party at the waypoint or the entry point, the
//! load's events) is a viewer's, after the frame (render's playsim.rs `take_transition`, then
//! `PlaySim::enter_at`), or a caller's that runs the simulation alone (`Server::enter_module_at`
//! `enter_module_without_save`, then `load::run_load`). Every decision is written to
//! `Presented::log` (one line each, with its inputs) for the viewer to print.

use tsl_app::forwarders::Handle;
use tsl_app::module_start::{self, ExecuteLoad, StartModule};
use tsl_module::save_game::{self, AreaExits, AutosaveChoice, RemoveFile};
use tsl_nwscript::commands::INVALID;
use tsl_world::ObjectId;

use crate::script::{Observer, Runner};
use crate::transition::Destination;

/// How many log lines a server keeps for a viewer that never takes them.
pub const KEEP: usize = 512;

/// A line for the module change's log (`Presented::log`).
pub fn note(runner: &mut Runner, line: String) {
    let log = &mut runner.server.presentation.log;
    if log.len() >= KEEP {
        log.remove(0);
    }
    log.push(format!("module change: {line}"));
}

/// The lines since the last call.
pub fn take_log(runner: &mut Runner) -> Vec<String> {
    std::mem::take(&mut runner.server.presentation.log)
}

/// MainLoop's StartNewModule: tsl-app's lift over the simulation; its answer.
pub fn start_new_module(runner: &mut Runner, observer: &mut dyn Observer) -> u32 {
    let module = runner.server.presentation.module.clone();
    let waypoint = runner.server.presentation.waypoint.clone();
    note(runner, format!("StartNewModule({module:?}), waypoint {waypoint:?}, from {}", runner.server.module.name));
    let mut s = SimStart { runner, observer, modulesave: None, waypoint };
    let answer = module_start::start_new_module(&mut s, module.as_bytes());
    note(s.runner, format!("StartNewModule answered {answer}"));
    answer
}

/// The modules folder's file for `module` of `resource_type` (.mod or .rim), ignoring case.
fn module_file_exists(game: &std::path::Path, module: &[u8], resource_type: u16) -> bool {
    let ext = match resource_type {
        module_start::TYPE_MOD => "mod",
        module_start::TYPE_RIM => "rim",
        _ => return false,
    };
    let want = format!("{}.{ext}", String::from_utf8_lossy(module)).to_ascii_lowercase();
    let Ok(dir) = std::fs::read_dir(game) else { return false };
    let Some(modules) = dir.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("modules")) else { return false };
    std::fs::read_dir(modules.path()).into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().to_ascii_lowercase() == want)
}

struct SimStart<'a> {
    runner: &'a mut Runner,
    observer: &'a mut dyn Observer,
    /// modulesave.2da once loaded (its handle is 1).
    modulesave: Option<tsl_formats::twoda::TwoDA>,
    /// the waypoint the move starts at.
    waypoint: String,
}

impl SimStart<'_> {
    fn note(&mut self, line: String) {
        note(self.runner, line);
    }
}

impl StartModule for SimStart<'_> {
    fn module_change(&mut self) -> u32 {
        let v = self.runner.server.presentation.module_change;
        if v == 1 {
            self.note("is 1: a module change is in progress, this one is refused (0)".into());
        }
        v
    }
    fn set_module_change(&mut self, value: u32) {
        self.runner.server.presentation.module_change = value;
        self.note(format!("= {value}"));
    }
    fn set_pifo_ok(&mut self, value: u32) {
        self.note(format!("= {value}"));
    }
    fn next_load_screen_hint(&mut self, module: &[u8]) -> u32 {
        self.note(format!("the load screen's hint for {:?}: the viewer's loading screen picks it", String::from_utf8_lossy(module)));
        0
    }
    fn set_load_screen_hint(&mut self, _strref: u32) {}
    fn set_load_screen_hint_update_timer(&mut self, _value: u32) {}
    fn set_can_send_dialog(&mut self, value: u32) {
        self.note(format!("SetCanSendDialog({value}): the client's"));
    }
    fn set_global_dialog_state(&mut self, value: u32) {
        let was = self.runner.server.dialogue.gui_state;
        crate::dialogue::set_gui_state(self.runner, value, "the module change's SetGlobalDialogState (StartNewModule)".to_string());
        self.note(format!("SetGlobalDialogState({value}) (was {was})"));
    }
    fn close_dialog(&mut self) {
        // The client's call: kept for the viewer, which closes its window on the area it shows (play_ui.rs).
        self.runner.server.presentation.close_dialog_asked = true;
        self.note("CloseDialog: the viewer's (its window closes on the area it still shows)".into());
    }
    fn stop_all_one_shots(&mut self) {
        self.note("StopAllOneShots: the viewer's sound".into());
    }
    fn play_load_module_movies(&mut self) {
        let s = &mut self.runner.server;
        let listed = s.movies.load.clone();
        let (disabled, going) = (s.movies.disabled, s.movies.load_playing);
        let crate::server::Server { movies, clock, .. } = s;
        let played = movies.play_load_movies(clock);
        self.note(match (played, listed.is_empty()) {
            (true, _) => format!("PlayLoadModuleMovies: {} requested before the move, the world timer paused", listed.join(", ")),
            (false, true) => "PlayLoadModuleMovies: no movies listed".into(),
            (false, false) => format!("PlayLoadModuleMovies: {} not played (Disable Movies {disabled}, movies already going {going})", listed.join(", ")),
        });
    }
    fn add_modules_directory(&mut self) {}
    fn remove_modules_directory(&mut self) {}
    fn exists(&mut self, module: &[u8], resource_type: u16) -> bool {
        let name = String::from_utf8_lossy(module);
        let overlay = resource_type == module_start::TYPE_MOD && tsl_resman::overlay_module(&name.to_ascii_lowercase()).is_some();
        let found = overlay || module_file_exists(&self.runner.server.game, module, resource_type);
        self.note(format!(
            "MODULES:{name}.{} {}",
            if resource_type == module_start::TYPE_MOD { "mod" } else { "rim" },
            if overlay { "found (overlay)" } else if found { "found" } else { "not there" }
        ));
        found
    }
    fn run_area_exit_script(&mut self) {
        save_game::players_leave_areas(self);
    }
    fn save_players_pifo(&mut self) -> u32 {
        self.note("(TEMP:pifo): 1, the player is carried at the move (Server::enter_module_at / enter_module_without_save)".into());
        1
    }
    fn save_module_state(&mut self) -> u32 {
        self.note("(the module's state kept): 1, kept at the move (lifecycle::leave_module)".into());
        1
    }
    fn load_modulesave(&mut self) -> Option<Handle> {
        let bytes = self.runner.server.resman.read("modulesave", tsl_formats::ResType(2017)).ok().flatten();
        self.modulesave = bytes.and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok());
        self.note(format!("modulesave.2da {}", if self.modulesave.is_some() { "loaded" } else { "didn't load" }));
        self.modulesave.as_ref().map(|_| 1)
    }
    fn delete_table(&mut self, _table: Handle) {}
    fn module_enter_save_cleanup(&mut self, module: &[u8], table: Handle) {
        let Some(t) = self.modulesave.take().filter(|_| table != 0) else {
            self.note("DoModuleEnterSaveCleanup: no modulesave.2da, nothing removed".into());
            return;
        };
        let module = String::from_utf8_lossy(module).into_owned();
        let group = save_game::save_group_cleanup(&t, &module);
        self.note(format!("DoModuleEnterSaveCleanup({module}): the save group's modules {group:?}"));
        save_game::module_enter_save_cleanup(self, &t, &module);
        self.modulesave = Some(t);
    }
    fn autosave_on_entering_module(&mut self, module: &[u8], table: Handle) -> u32 {
        let Some(t) = self.modulesave.take().filter(|_| table != 0) else { return 1 };
        let module = String::from_utf8_lossy(module).into_owned();
        let cell = save_game::Table::string_entry(&t, save_game::Row::Label(&module), save_game::AUTOSAVE_ON_ENTER);
        let answer = save_game::auto_save_on_entering_module(self, &t, &module);
        self.note(format!("AutoSaveOnEnteringModule({module}): AutoSaveOnEnter {cell:?}, 0: {answer}"));
        self.modulesave = Some(t);
        answer
    }
    fn pc_autosave(&mut self, module: &[u8], _table: Handle) {
        self.note(format!("DoPCAutosave({}): no autosave pending (the simulation writes no transition save)", String::from_utf8_lossy(module)));
    }
    fn has_module(&mut self) -> bool {
        true
    }
    fn execute_load_module(&mut self, module: &[u8]) -> u32 {
        module_start::execute_load_module(self, module)
    }
}

impl AreaExits for SimStart<'_> {
    fn players(&mut self) -> Vec<Option<(u32, u32)>> {
        let pc = self.runner.server.party.creatures.first().copied().unwrap_or(INVALID);
        let in_area = self.runner.server.area.as_ref().is_some_and(|a| a.creature(ObjectId(pc)).is_some());
        let area = self.runner.server.area_id();
        self.note(format!(": the player {pc:#x} {}", if in_area { format!("leaves the area {area:#x}") } else { "is in no area".into() }));
        vec![in_area.then_some((pc, area))]
    }
    fn set_exiting_object(&mut self, area: u32, creature: u32) {
        self.runner.server.state_mut(area).records.exiting = creature;
    }
    fn run_area_script(&mut self, area: u32, script: u32) {
        let name = self.runner.server.area_header.scripts.get(script as usize).cloned().unwrap_or_default();
        if name.is_empty() {
            self.note(format!("the area {area:#x} has no OnExit script"));
            return;
        }
        self.note(format!("the area's OnExit {:?} runs with the area {area:#x} as the caller", String::from_utf8_lossy(&name)));
        let ran = self.runner.run_script(&name, area, &mut *self.observer);
        self.note(format!("the area's OnExit {:?}: {}", String::from_utf8_lossy(&name), match ran {
            Some(Ok(())) => "ran".to_string(),
            Some(Err(e)) => format!("stopped: {e:?}"),
            None => "no such script".to_string(),
        }));
    }
}

impl RemoveFile for SimStart<'_> {
    fn remove_file(&mut self, name: &str, _restype: u16) {
        let module = name.strip_prefix(save_game::GAME_IN_PROGRESS).unwrap_or(name).to_ascii_lowercase();
        let removed = self.runner.server.visited.remove(&module).is_some();
        // The module being left is not in `visited` yet: kept it before this cleanup in
        // the engine, the simulation keeps it at the move, which drops it again (`dropped_on_enter`).
        let leaving = self.runner.server.module.name.eq_ignore_ascii_case(&module);
        self.runner.server.presentation.dropped_on_enter.push(module);
        self.note(format!(
            "{name}.sav {}",
            match (removed, leaving) {
                (true, _) => "removed (its kept state dropped)",
                (false, true) => "the module being left: its state is kept by first and dropped at the move",
                (false, false) => "not kept: nothing to remove",
            }
        ));
    }
}

impl AutosaveChoice for SimStart<'_> {
    fn autosave_flag(&mut self) -> u32 {
        0
    }
    fn autosave_option(&mut self) -> bool {
        true
    }
    fn clear_autosave_flags(&mut self) {}
}

impl ExecuteLoad for SimStart<'_> {
    fn module_name(&mut self) -> Option<Vec<u8>> {
        Some(self.runner.server.module.name.as_bytes().to_vec())
    }
    fn clear_log_counters(&mut self, _text: &[u8]) {}
    fn send_start_new_module(&mut self) {}
    fn clear_input_events(&mut self) {}
    fn clear_module_globals(&mut self) {}
    fn reset_drive_acceleration(&mut self) {}
    fn pause_client_timer(&mut self) {}
    fn pause_server_timer(&mut self) {
        // The module loads whole between two frames: the client's MainLoop unpauses the timers once
        // it has, so the pause around the load leaves the world timer as it was (paused only by
        // the load movies, until they are over).
        self.note(format!("ExecuteLoadModule: the timers paused around the load leave the world timer as it was (paused {})", self.runner.server.clock.paused));
    }
    fn snapshot_client_timer(&mut self) {}
    fn snapshot_server_timer(&mut self) {}
    fn disable_input(&mut self) {}
    fn load_module(&mut self, module: &[u8]) -> u32 {
        let waypoint = self.waypoint.clone();
        match Destination::of(waypoint.as_bytes(), module) {
            Some(d) => {
                self.note(format!("LoadModule({}): the move handed over (to {:?} at {:?})", String::from_utf8_lossy(module), d.module, String::from_utf8_lossy(&d.tag)));
                self.runner.transitions.push(d);
                0
            }
            None => {
                self.note("LoadModule: no module name".into());
                0
            }
        }
    }
}
