//! The simulation's frame in CServerExoAppInternal::MainLoop's order: `Runner::frame`
//! runs tsl-app's `mainloop::main_loop` (the game's frame step by step, with its branch
//! conditions) over `SimFrame`, which answers each of MainLoop's calls with what the simulation
//! has for it. What the simulation does not model answers as the game's server does when there
//! is nothing to do:
//!
//! The doors that finished swinging (the client's door event) and the visual effects sent to the
//! viewer follow the frame in `Runner::frame`: they are the client's, not MainLoop's.

use tsl_app::forwarders::Handle;
use tsl_app::mainloop::{Calendar, Frame, LoadState};
use tsl_app::pause::Timer;
use tsl_world::ObjectId;

use crate::script::{Observer, Runner};

/// One server frame of the simulation as MainLoop's host.
pub struct SimFrame<'a> {
    pub runner: &'a mut Runner,
    pub observer: &'a mut dyn Observer,
    /// The frame's real time in microseconds: what SetSnapshotTime moves the world timer on by.
    pub elapsed_us: u64,
    /// When kept: each of MainLoop's calls, by name, in order.
    pub trace: Option<Vec<&'static str>>,
    /// The game is paused ( answers 1: CServerExoAppInternal bit 1, which
    /// SetPauseState sets): MainLoop takes no snapshot of the world timer, so the world's time
    /// stands still while the rest of the frame runs.
    pub paused: bool,
}

impl<'a> SimFrame<'a> {
    pub fn new(runner: &'a mut Runner, observer: &'a mut dyn Observer, elapsed_us: u64) -> SimFrame<'a> {
        SimFrame { runner, observer, elapsed_us, trace: None, paused: false }
    }

    fn note(&mut self, call: &'static str) {
        if let Some(t) = self.trace.as_mut() {
            t.push(call);
        }
    }
}

impl Frame for SimFrame<'_> {
    fn quarter_hour(&mut self) {
        self.note("internal");
    }
    fn load_state(&mut self) -> LoadState {
        self.note("the load state");
        LoadState::default()
    }
    fn set_load_state(&mut self, _state: &LoadState) {
        self.note("the load state written");
    }
    fn active_pause_state(&mut self) -> u8 {
        self.note("internal");
        u8::from(self.paused)
    }
    fn snapshot_time(&mut self, t: Timer) {
        match t {
            Timer::World => {
                self.note("SetSnapshotTime(the world timer)");
                self.runner.server.clock.advance(self.elapsed_us);
            }
            Timer::Timestop => self.note("SetSnapshotTime(the time-stop timer)"),
            Timer::Pause => self.note("SetSnapshotTime(the pause timer)"),
        }
    }
    fn process_received_frames(&mut self, process: u32) {
        self.note(if process == 1 { "ProcessReceivedFrames(1)" } else { "ProcessReceivedFrames(0)" });
        // CNetLayer::ProcessReceivedFrames on the server's own layer: the client's
        // replies, with client updates on (client_update/mod.rs); with 0 it hands nothing on.
        if process == 1 {
            crate::client_update::pump_server(self.runner);
        }
    }
    fn update_status_loop(&mut self) {
        self.note("UpdateStatusLoop");
    }
    fn temp_death_update(&mut self) {
        self.note("TempDeathUpdate");
        // tsl-party's lift over the party, while a viewer plays the client (party_world.rs `TempDeath`).
        let _ = crate::party_world::temp_death_update(self.runner, self.elapsed_us);
    }
    fn update_map_data(&mut self) {
        self.note("UpdateMapData");
    }
    fn server_mode(&mut self) -> i16 {
        self.note("the server mode");
        2
    }
    fn set_server_mode(&mut self, _mode: i16) {
        self.note("the server mode written");
    }
    fn update_state(&mut self) {
        self.note("UpdateState");
        self.runner.update_state(&mut *self.observer);
    }
    fn update_clients_flag(&mut self) -> u32 {
        self.note("internal");
        0
    }
    fn update_client_game_objects(&mut self, flag: u32) {
        self.note("UpdateClientGameObjects");
        let t0 = std::time::Instant::now();
        // for player 0, with client updates on (client_update/mod.rs).
        crate::client_update::update_client_game_objects(self.runner, flag);
        let elapsed_ns = t0.elapsed().as_nanos() as u64;
        crate::ai_update::update_sim_frame_telemetry(|t| {
            t.client_update_ms += elapsed_ns as f32 / 1e6;
        });
        if crate::ai_update::walk_prof_enabled() {
            crate::ai_update::WALK_PROF_DATA.with(|d| d.borrow_mut().clupd_ns += elapsed_ns);
        }
    }
    fn clear_update_clients_flag(&mut self) {
        self.note("cleared");
    }
    fn move_to_module(&mut self) -> u32 {
        self.note("internal");
        // StartNewModule's flag (presentation.rs).
        self.runner.server.presentation.move_to_module
    }
    fn clear_move_to_module(&mut self) {
        self.note("cleared");
        self.runner.server.presentation.move_to_module = 0;
    }
    fn gui_f4(&mut self) -> u32 {
        self.note("the in-game GUI's");
        0
    }
    fn set_global_number_zero(&mut self, name: &str) {
        self.note("a global number set to 0");
        // : only a NUMBER the catalogue has.
        let was = self.runner.server.globals.get(name.as_bytes(), tsl_nwscript::commands::globals::Kind::Number);
        let set = self.runner.server.globals.set(name.as_bytes(), tsl_nwscript::commands::globals::Kind::Number, 0);
        crate::module_change::note(self.runner, format!("{name} {}", if set { format!("set to 0 (was {was})") } else { "not in the catalogue: unchanged".into() }));
    }
    fn world_time(&mut self) -> (u32, u32) {
        self.note("GetWorldTime");
        let t = self.runner.server.clock.world_time().unwrap_or((0, 0));
        if self.runner.server.presentation.move_to_module == 1 {
            crate::module_change::note(self.runner, format!("the world time kept for the next module: day {}, time of day {} ms (the clock goes with the party)", t.0, t.1));
        }
        t
    }
    fn convert_from_time_of_day(&mut self, time: u32) -> [u32; 4] {
        self.note("ConvertFromTimeOfDay");
        let t = self.runner.server.clock.convert_from_time_of_day(time);
        [t.hour, t.minute, t.second, t.millisecond]
    }
    fn module_calendar(&mut self) -> Calendar {
        self.note("the module's calendar");
        Calendar::default()
    }
    fn set_move_to_calendar(&mut self, _year: u32, _month: u8, _day: u8, _hour: u8, _minute: u16, _second: u16, _ms: u16) {
        self.note("internal");
    }
    fn set_move_to_paused_time_of_day(&mut self, _time: u32) {
        self.note("SetMoveToPausedTimeOfDay");
    }
    fn set_move_to_paused_calendar_day(&mut self, _day: u32) {
        self.note("SetMoveToPausedCalendarDay");
    }
    fn update_party_members(&mut self) {
        self.note("UpdateMembers");
        let members = self.runner.server.party.creatures.len().saturating_sub(1);
        crate::module_change::note(self.runner, format!("UpdateMembers(0): the party's {members} members are written at the move (Server::enter_module_at / enter_module_without_save)"));
    }
    fn start_new_module(&mut self) {
        self.note("StartNewModule");
        crate::module_change::start_new_module(&mut *self.runner, &mut *self.observer);
    }
    fn player_creature_id(&mut self) -> u32 {
        self.note("GetPlayerCreatureId");
        self.runner.server.party.controlled_creature()
    }
    fn creature_by_id(&mut self, id: u32) -> Handle {
        self.note("GetCreatureByGameObjectID");
        let found = self.runner.server.area.as_ref().is_some_and(|a| a.creature(ObjectId(id)).is_some());
        if found && id != 0 { id } else { 0 }
    }
    fn object_area(&mut self, object: Handle) -> Handle {
        self.note("GetArea");
        if object == 0 || self.runner.server.area.is_none() { 0 } else { self.runner.server.area_id() }
    }
    fn area_not_ready_to_display(&mut self) -> u32 {
        self.note("GetAreaNotReadyToDisplay");
        0
    }
    fn autosave_pending(&mut self) -> u32 {
        self.note("internal");
        u32::from(self.runner.server.autosave_pending)
    }
    fn clear_autosave_pending(&mut self) {
        self.note("cleared");
        self.runner.server.autosave_pending = false;
    }
    fn client_party_character(&mut self, slot: u32) -> Handle {
        self.note("GetCharacter");
        let p = &self.runner.server.party;
        let id = p.client_slots.get(slot as usize).or_else(|| p.creatures.get(slot as usize)).copied().unwrap_or(0);
        if id != tsl_nwscript::commands::INVALID { id } else { 0 }
    }
    fn server_creature(&mut self, client_creature: Handle) -> Handle {
        self.note("GetServerCreature");
        client_creature
    }
    fn current_hit_points(&mut self, creature: Handle) -> i16 {
        self.note("GetCurrentHitPoints");
        self.runner.creature_of(creature).map_or(0, |c| c.data.object.current_hp as i16)
    }
    fn save_disk_check(&mut self) -> u32 {
        self.note("internal");
        1
    }
    fn save_autosave(&mut self) {
        self.note("SaveGame(AUTOSAVE)");
        self.runner.server.autosave_requested = true;
    }
    fn gui_conversation(&mut self) -> u32 {
        self.note("the in-game GUI's");
        0
    }
    fn set_gui_f78(&mut self) {
        self.note("the in-game GUI's set");
    }
    fn fade_in(&mut self) {
        self.note("StartGlobalFade");
    }
    fn set_can_send_dialog(&mut self, _value: u32) {
        self.note("SetCanSendDialog");
    }
    fn set_global_unpauseable_state(&mut self, _value: u32) {
        self.note("SetGlobalUnpauseableState");
    }
    fn start_area_sounds(&mut self) {
        self.note("StartSounds");
    }
    fn flag_100bc(&mut self) -> u32 {
        self.note("internal");
        0
    }
    fn clear_flag_100bc(&mut self) {
        self.note("cleared");
    }
    fn export_characters(&mut self) {
        self.note("internal");
    }
    fn flag_100c0(&mut self) -> u32 {
        self.note("internal");
        0
    }
    fn clear_flag_100c0(&mut self) {
        self.note("cleared");
    }
    fn send_first_player(&mut self) {
        self.note("internal");
    }
    fn module(&mut self) -> Handle {
        self.note("GetModule");
        0
    }
    fn load_from_save(&mut self) -> u32 {
        self.note("internal");
        0
    }
    fn copy_module_file(&mut self, _from: &[u8], _to: &[u8], _file_type: u16) -> u32 {
        self.note("internal");
        0
    }
    fn deal_with_load_game_error(&mut self, _code: u32) {
        self.note("DealWithLoadGameError");
    }
    fn clear_gui_1024(&mut self) {
        self.note("the in-game GUI's cleared");
    }
    fn new_module(&mut self, _name: &[u8], _from_saved_state: bool) -> Handle {
        self.note("CSWSModule");
        0
    }
    fn set_module_id_from(&mut self, _module: Handle) {
        self.note("internal");
    }
    fn mark_rsv(&mut self, _module: Handle, _name: &[u8]) {
        self.note("the module's");
    }
    fn load_module_start(&mut self, _module: Handle, _name: &[u8], _from_save: u32) -> u32 {
        self.note("LoadModuleStart");
        0
    }
    fn party_before_area_step(&mut self) {
        self.note("internal");
    }
    fn load_area_step(&mut self, _module: Handle, _step: u32, _areas: u32) -> u32 {
        self.note("internal");
        0
    }
    fn load_module_finish(&mut self, _module: Handle) -> u32 {
        self.note("LoadModuleFinish");
        0
    }
    fn standalone_server(&mut self) -> u8 {
        self.note("the byte at");
        0
    }
    fn clear_module_change(&mut self) {
        self.note("cleared");
    }
    fn end_load_bar_stall(&mut self) {
        self.note("EndStallEvent");
    }
    fn send_server_status(&mut self) {
        self.note("SendServerToPlayerServerStatus_Status");
    }
    fn send_admin_server_status(&mut self) {
        self.note("SendServerToServerAdminServerStatus");
    }
    fn pending_players(&mut self) -> Vec<u32> {
        self.note("internal");
        Vec::new()
    }
    fn client_by_id(&mut self, _id: u32) -> Handle {
        self.note("internal");
        0
    }
    fn send_pending_player(&mut self, _client: Handle) {
        self.note("internal");
    }
    fn clear_pending_players(&mut self) {
        self.note("emptied");
    }
    fn save_step(&mut self) {
        self.note("internal");
    }
    fn clear_log_counters(&mut self) {
        self.note("ClearLogCounters");
    }
    fn high_resolution_timer(&mut self) -> u64 {
        self.note("GetHighResolutionTimer");
        self.runner.server.clock.snapshot
    }
    fn update_shutdown_timer(&mut self, _now: u64) -> u32 {
        self.note("UpdateShutdownTimer");
        0
    }
    fn shutdown_player_count(&mut self) -> u32 {
        self.note("internal");
        0
    }
    fn shutdown(&mut self, _a: u32, _b: u32) {
        self.note("Shutdown");
    }
    fn destroy_server(&mut self) {
        self.note("DestroyServer");
    }
    fn tick(&mut self, _now: u64) {
        self.note("internal");
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::script::Lenient;
    use crate::server::Server;

    fn env_or(var: &str, default: &str) -> PathBuf {
        std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
    }

    /// The 301NAR-party test save with its load run (None without the install or the save).
    fn runner() -> Option<(Runner, Lenient)> {
        let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
        let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("301NAR-party");
        if !game.join("chitin.key").exists() || !save.is_dir() {
            eprintln!("no install or 301NAR-party test save; skipped");
            return None;
        }
        let defs = crate::script::definitions(&game).unwrap();
        let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
        let mut lenient = Lenient::new(&r.scripts.defs);
        crate::load::run_load(&mut r, 0, &mut lenient);
        Some((r, lenient))
    }

    /// A running frame calls what tsl-app's `main_loop` calls, in the game's order (tsl-app's
    /// mainloop.rs tests pin that order to MainLoop's code); the simulation's own work in it is
    /// the world timer's snapshot, then UpdateState, once each.
    #[test]
    fn the_frame_is_main_loops() {
        let Some((mut r, mut lenient)) = runner() else { return };
        let before = r.server.clock.snapshot;
        let mut f = SimFrame::new(&mut r, &mut lenient, 33_333);
        f.trace = Some(Vec::new());
        assert_eq!(tsl_app::mainloop::main_loop(&mut f), 0);
        let trace = f.trace.take().unwrap();
        assert_eq!(
            trace,
            [
                "internal",
                "the load state",
                "internal",
                "SetSnapshotTime(the world timer)",
                "internal",
                "SetSnapshotTime(the time-stop timer)",
                "SetSnapshotTime(the pause timer)",
                "ProcessReceivedFrames(1)",
                "UpdateStatusLoop",
                "TempDeathUpdate",
                "UpdateMapData",
                "the load state",
                "the server mode",
                "UpdateState",
                "internal",
                "UpdateClientGameObjects",
                "cleared",
                "internal",
                "the load state",
                // The autosave's checks: the player's creature, twice, and its area.
                "GetPlayerCreatureId",
                "GetCreatureByGameObjectID",
                "GetPlayerCreatureId",
                "GetCreatureByGameObjectID",
                "GetArea",
                "GetAreaNotReadyToDisplay",
                "internal",
                "cleared",
                "internal",
                "internal",
                "GetHighResolutionTimer",
                "UpdateShutdownTimer",
                "GetHighResolutionTimer",
                "internal",
            ]
        );
        // The world timer moved on by the frame's time (at its rate), and nothing else moved it.
        let rate = r.server.clock.scale as u64;
        assert_eq!(r.server.clock.snapshot, before + 33_333 * rate / 100);
    }

    /// A paused frame: MainLoop takes no world timer snapshot (it is
    /// asked twice, and, as in a running frame) and runs everything after it
    /// UpdateState and UpdateClientGameObjects among it; the world timer does not move.
    #[test]
    fn the_paused_frame_takes_no_world_snapshot() {
        let Some((mut r, mut lenient)) = runner() else { return };
        let before = (r.server.clock.snapshot, r.server.clock.previous_snapshot);
        let mut f = SimFrame::new(&mut r, &mut lenient, 33_333);
        f.paused = true;
        f.trace = Some(Vec::new());
        assert_eq!(tsl_app::mainloop::main_loop(&mut f), 0);
        let trace = f.trace.take().unwrap();
        assert_eq!(&trace[..6], ["internal", "the load state", "internal", "internal", "SetSnapshotTime(the time-stop timer)", "SetSnapshotTime(the pause timer)"]);
        assert!(!trace.contains(&"SetSnapshotTime(the world timer)"));
        for call in ["ProcessReceivedFrames(1)", "UpdateState", "UpdateClientGameObjects"] {
            assert_eq!(trace.iter().filter(|&&c| c == call).count(), 1, "{call}");
        }
        assert_eq!((r.server.clock.snapshot, r.server.clock.previous_snapshot), before);
        r.frame_paused(33_333, &mut lenient);
        assert_eq!((r.server.clock.snapshot, r.server.clock.previous_snapshot), before);
    }

    /// `Runner::frame` is that frame, then the client's doors and effects: its world timer moves
    /// as the snapshot alone moves it, frame after frame.
    #[test]
    fn runner_frame_runs_main_loop() {
        let Some((mut r, mut lenient)) = runner() else { return };
        let mut clock = r.server.clock;
        for _ in 0..5 {
            r.frame(33_333, &mut lenient);
            clock.advance(33_333);
            assert_eq!((r.server.clock.snapshot, r.server.clock.previous_snapshot), (clock.snapshot, clock.previous_snapshot));
        }
    }
}
