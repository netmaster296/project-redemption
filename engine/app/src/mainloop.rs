//! CServerExoAppInternal::MainLoop: the server's frame, step by step
//! with the game's branch conditions; and the functions it leans on that are this package's
//! (DealWithLoadGameError, ContinueMessageProcessing, UpdateClientGameObjects and the per-player
//! update, HandleMessage, Shutdown, the save step's load bar ).
//!
//! The frame, as the engine has it:

use crate::forwarders::Handle;
use crate::pause::Timer;

/// The app manager's load state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadState {
    /// [0]: a load in progress (LoadModule sets it).
    pub loading: u32,
    /// +4: 1 a module, 3 a saved state's module, 2 a save.
    pub kind: u32,
    /// +8: the areas loaded so far.
    pub step: u32,
    /// : the areas to load (0 until LoadModuleStart counted them).
    pub areas: u32,
    pub field_10: u32,
    /// : LoadModuleFinish has run.
    pub finished: u32,
    pub name: Vec<u8>,
    pub from: Vec<u8>,
    pub to: Vec<u8>,
    /// : the file's resource type (a word: 0x7db.mod, 0xbba.rim, 0x809.sav, 0xbc1.rsv).
    pub file_type: u16,
    /// : the load's error (0 none).
    pub error: u32,
}

/// The module file types that make a CSWSModule from a saved state.
pub const TYPE_SAV: u16 = 0x809;
pub const TYPE_RSV: u16 = 0xbc1;

pub const CONVERSION_NUMBERS: [&str; 3] = ["000_Human_Conf_Active", "000_Beast_Conf_Active", "000_Droid_Conf_Active"];

/// The client party's slots the autosave looks at.
pub const PARTY_SLOTS: u32 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Calendar {
    pub year: u32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub field_1d8: u32,
    pub field_1dc: u8,
}

/// The server's frame as MainLoop sees it: one method per call it makes and field it reads or
/// writes, in the game's terms.
pub trait Frame {
    fn quarter_hour(&mut self);
    /// The app manager's load state (read whole; MainLoop reads its first dword afresh at each
    /// test, so a host whose load state changes inside the frame answers the new one).
    fn load_state(&mut self) -> LoadState;
    /// The load state written back (the load finish's fields).
    fn set_load_state(&mut self, state: &LoadState);
    fn active_pause_state(&mut self) -> u8;
    /// SetSnapshotTime on the timer the field points at.
    fn snapshot_time(&mut self, t: Timer);
    /// CNetLayer::ProcessReceivedFrames(process) and UpdateStatusLoop.
    fn process_received_frames(&mut self, process: u32);
    fn update_status_loop(&mut self);
    /// CServerExoAppInternal::TempDeathUpdate (tsl-party's `death`) and UpdateMapData (the save
    /// orchestration's).
    fn temp_death_update(&mut self);
    fn update_map_data(&mut self);
    /// The server mode read / written.
    fn server_mode(&mut self) -> i16;
    fn set_server_mode(&mut self, mode: i16);
    /// CServerAIMaster::UpdateState.
    fn update_state(&mut self);
    fn update_clients_flag(&mut self) -> u32;
    fn update_client_game_objects(&mut self, flag: u32);
    fn clear_update_clients_flag(&mut self);
    /// read / cleared.
    fn move_to_module(&mut self) -> u32;
    fn clear_move_to_module(&mut self);
    /// The in-game GUI's (a module change waits while it is set).
    fn gui_f4(&mut self) -> u32;
    /// on the global variable table: a global number set to 0.
    fn set_global_number_zero(&mut self, name: &str);
    /// GetWorldTimer.GetWorldTime: (calendar day, time of day).
    fn world_time(&mut self) -> (u32, u32);
    /// CWorldTimer::ConvertFromTimeOfDay(time): its four dword outs (hours, minutes, seconds,
    /// milliseconds).
    fn convert_from_time_of_day(&mut self, time: u32) -> [u32; 4];
    /// GetModule's.
    fn module_calendar(&mut self) -> Calendar;
    #[allow(clippy::too_many_arguments)]
    fn set_move_to_calendar(&mut self, year: u32, month: u8, day: u8, hour: u8, minute: u16, second: u16, ms: u16);
    /// SetMoveToPausedTimeOfDay / SetMoveToPausedCalendarDay.
    fn set_move_to_paused_time_of_day(&mut self, time: u32);
    fn set_move_to_paused_calendar_day(&mut self, day: u32);
    /// CSWPartyTable::UpdateMembers(0).
    fn update_party_members(&mut self);
    /// CServerExoAppInternal::StartNewModule.
    fn start_new_module(&mut self);
    /// CServerExoApp::GetPlayerCreatureId, GetCreatureByGameObjectID, CSWSObject::GetArea.
    fn player_creature_id(&mut self) -> u32;
    fn creature_by_id(&mut self, id: u32) -> Handle;
    fn object_area(&mut self, object: Handle) -> Handle;
    /// CClientExoApp::GetAreaNotReadyToDisplay.
    fn area_not_ready_to_display(&mut self) -> u32;
    /// read / cleared.
    fn autosave_pending(&mut self) -> u32;
    fn clear_autosave_pending(&mut self);
    /// The client party's character in a slot (CClientExoApp::GetSWParty, CSWParty::GetCharacter).
    fn client_party_character(&mut self, slot: u32) -> Handle;
    /// CSWCCreature::GetServerCreature.
    fn server_creature(&mut self, client_creature: Handle) -> Handle;
    /// The creature's dispatch table (0): its current hit points (a short).
    fn current_hit_points(&mut self, creature: Handle) -> i16;
    /// : the save's disk check (the save orchestration's).
    fn save_disk_check(&mut self) -> u32;
    /// SaveGame(1, "AUTOSAVE", 0, 1) (the save orchestration's).
    fn save_autosave(&mut self);
    fn gui_conversation(&mut self) -> u32;
    fn set_gui_f78(&mut self);
    /// CGuiInGame::StartGlobalFade(1, 0.5, 1.0, &(0, 0, 0)).
    fn fade_in(&mut self);
    /// CClientExoApp::SetCanSendDialog(1), CGuiInGame::SetGlobalUnpauseableState(0),
    /// CSWCArea::StartSounds on the client module's area.
    fn set_can_send_dialog(&mut self, value: u32);
    fn set_global_unpauseable_state(&mut self, value: u32);
    fn start_area_sounds(&mut self);
    fn flag_100bc(&mut self) -> u32;
    fn clear_flag_100bc(&mut self);
    fn export_characters(&mut self);
    fn flag_100c0(&mut self) -> u32;
    fn clear_flag_100c0(&mut self);
    fn send_first_player(&mut self);
    /// CServerExoAppInternal::GetModule,.
    fn module(&mut self) -> Handle;
    fn load_from_save(&mut self) -> u32;
    /// : the module's file into CURRENTGAME:.
    fn copy_module_file(&mut self, from: &[u8], to: &[u8], file_type: u16) -> u32;
    /// CServerExoAppInternal::DealWithLoadGameError(code).
    fn deal_with_load_game_error(&mut self, code: u32);
    /// The in-game GUI's = 0.
    fn clear_gui_1024(&mut self);
    /// `operator new(0x244)` and CSWSModule(name, 0, from_saved_state); 0 when it fails.
    fn new_module(&mut self, name: &[u8], from_saved_state: bool) -> Handle;
    /// = the module's.
    fn set_module_id_from(&mut self, module: Handle);
    fn mark_rsv(&mut self, module: Handle, name: &[u8]);
    /// CSWSModule::LoadModuleStart(name, from_save): 0 or an error.
    fn load_module_start(&mut self, module: Handle, name: &[u8], from_save: u32) -> u32;
    fn party_before_area_step(&mut self);
    /// on the module: 0 or an error.
    fn load_area_step(&mut self, module: Handle, step: u32, areas: u32) -> u32;
    /// CSWSModule::LoadModuleFinish: 0 or an error.
    fn load_module_finish(&mut self, module: Handle) -> u32;
    /// The byte at (2 in a build with its own resource manager; the game's 0).
    fn standalone_server(&mut self) -> u8;
    /// = 0 (the module change over).
    fn clear_module_change(&mut self);
    /// CSWSMessage::SendServerToPlayerLoadBar_EndStallEvent(1, 0).
    fn end_load_bar_stall(&mut self);
    /// SendServerToPlayerServerStatus_Status(0xfffffff7), SendServerToServerAdminServerStatus(0xfffffff5).
    fn send_server_status(&mut self);
    fn send_admin_server_status(&mut self);
    fn pending_players(&mut self) -> Vec<u32>;
    fn client_by_id(&mut self, id: u32) -> Handle;
    fn send_pending_player(&mut self, client: Handle);
    fn clear_pending_players(&mut self);
    fn save_step(&mut self);
    fn clear_log_counters(&mut self);
    /// CExoTimers::GetHighResolutionTimer.
    fn high_resolution_timer(&mut self) -> u64;
    /// UpdateShutdownTimer(now) (pause.rs), Shutdown(a, b), CAppManager::DestroyServer.
    fn update_shutdown_timer(&mut self, now: u64) -> u32;
    fn shutdown_player_count(&mut self) -> u32;
    fn shutdown(&mut self, a: u32, b: u32);
    fn destroy_server(&mut self);
    /// (pause.rs `tick`; its answer unread).
    fn tick(&mut self, now: u64);
}

/// CServerExoAppInternal::MainLoop: one server frame.
/// Answers 0.
pub fn main_loop<F: Frame + ?Sized>(f: &mut F) -> u32 {
    f.quarter_hour();
    if f.load_state().loading == 0 {
        running_frame(f);
    } else {
        loading_frame(f);
    }
    let now = f.high_resolution_timer();
    if f.update_shutdown_timer(now) != 0 {
        if f.shutdown_player_count() != 0 {
            f.shutdown(0, 0);
        } else {
            f.destroy_server();
        }
    }
    let now = f.high_resolution_timer();
    f.tick(now);
    0
}

fn running_frame<F: Frame + ?Sized>(f: &mut F) {
    if f.active_pause_state() == 0 {
        f.snapshot_time(Timer::World);
    }
    if f.active_pause_state() != 2 {
        f.snapshot_time(Timer::Timestop);
    }
    f.snapshot_time(Timer::Pause);
    f.process_received_frames(1);
    f.update_status_loop();
    f.temp_death_update();
    f.update_map_data();
    if f.load_state().loading == 0 && f.server_mode() == 2 {
        f.update_state();
        let flag = f.update_clients_flag();
        f.update_client_game_objects(flag);
        f.clear_update_clients_flag();
    }
    // A local the compiler kept at 1 (`mov, 1` then `cmp, 1`).
    if f.move_to_module() == 1 && f.gui_f4() == 0 {
        module_change(f);
    }
    if f.load_state().loading == 0 {
        autosave(f);
    }
    if f.flag_100bc() == 1 {
        f.export_characters();
        f.clear_flag_100bc();
    }
    if f.flag_100c0() == 1 {
        f.send_first_player();
        f.clear_flag_100c0();
    }
}

fn module_change<F: Frame + ?Sized>(f: &mut F) {
    for name in CONVERSION_NUMBERS {
        f.set_global_number_zero(name);
    }
    let (day, time) = f.world_time();
    let [_hours, minutes, seconds, ms] = f.convert_from_time_of_day(time);
    // then writes its four dwords over the same locals: the hour passed on is
    // the module's, ConvertFromTimeOfDay's is lost.
    let calendar = f.module_calendar();
    f.set_move_to_calendar(calendar.year, calendar.month as u8, calendar.day as u8, calendar.hour as u8, minutes as u16, seconds as u16, ms as u16);
    f.set_move_to_paused_time_of_day(time);
    f.set_move_to_paused_calendar_day(day);
    f.update_party_members();
    f.start_new_module();
    f.clear_move_to_module();
}

fn autosave<F: Frame + ?Sized>(f: &mut F) {
    let id = f.player_creature_id();
    if f.creature_by_id(id) == 0 {
        return;
    }
    let id = f.player_creature_id();
    let creature = f.creature_by_id(id);
    if f.object_area(creature) == 0 || f.area_not_ready_to_display() != 0 {
        return;
    }
    if f.autosave_pending() == 1 {
        // Whether every client party member is down to a hit point or less.
        let mut all_down = true;
        for slot in 0..PARTY_SLOTS {
            let character = f.client_party_character(slot);
            if character == 0 {
                continue;
            }
            let server = f.server_creature(character);
            if f.current_hit_points(server) > 1 {
                all_down = false;
                break;
            }
        }
        if !all_down {
            if f.save_disk_check() != 0 && f.server_mode() == 2 {
                f.save_autosave();
            } else {
                if f.gui_conversation() != 0 {
                    f.set_gui_f78();
                } else {
                    f.fade_in();
                }
                f.set_can_send_dialog(1);
                f.set_global_unpauseable_state(0);
                f.start_area_sounds();
            }
        }
    }
    f.clear_autosave_pending();
}

fn loading_frame<F: Frame + ?Sized>(f: &mut F) {
    f.process_received_frames(0);
    f.update_status_loop();
    let mut st = f.load_state();
    if st.error != 0 {
        return;
    }
    if st.kind == 1 || st.kind == 3 {
        let mut module = f.module();
        let from_save = (f.load_from_save() != 0) as u32;
        if st.areas == 0 {
            let (name, from, to, file_type) = (st.name.clone(), st.from.clone(), st.to.clone(), st.file_type);
            if f.copy_module_file(&from, &to, file_type) == 0 {
                f.deal_with_load_game_error(5);
            } else {
                f.clear_gui_1024();
                module = f.new_module(&name, file_type == TYPE_SAV || file_type == TYPE_RSV);
                if module == 0 {
                    f.deal_with_load_game_error(5);
                    return;
                }
                f.set_module_id_from(module);
                if file_type == TYPE_RSV {
                    f.mark_rsv(module, &name);
                }
                let r = f.load_module_start(module, &name, from_save);
                if r != 0 {
                    f.deal_with_load_game_error(r);
                }
            }
        } else if st.step < st.areas {
            f.party_before_area_step();
            let r = f.load_area_step(module, st.step, st.areas);
            if r != 0 {
                f.deal_with_load_game_error(r);
            }
        } else if st.finished != 1 {
            let r = f.load_module_finish(module);
            if r != 0 {
                f.deal_with_load_game_error(r);
                return;
            }
            // The finish's error handling may have changed the state; the engine writes through
            // the same pointer, so re-read before the writes.
            st = f.load_state();
            st.finished = 1;
            if f.standalone_server() == 2 {
                st.finished = 0;
                st.loading = 0;
                st.kind = 0;
            }
            f.set_load_state(&st);
            f.set_server_mode(1);
            f.clear_module_change();
            f.end_load_bar_stall();
            f.send_server_status();
            f.send_admin_server_status();
            let pending = f.pending_players();
            if !pending.is_empty() {
                for id in pending {
                    let client = f.client_by_id(id);
                    if client != 0 {
                        f.send_pending_player(client);
                    }
                }
                f.clear_pending_players();
            }
        }
    } else if st.kind == 2 {
        f.save_step();
        f.clear_log_counters();
    }
}

/// What DealWithLoadGameError calls.
pub trait LoadError {
    /// CServerExoAppInternal::UnloadModule (tsl-module's `unload`).
    fn unload_module(&mut self);
    fn load_state(&mut self) -> LoadState;
    fn set_load_state(&mut self, state: &LoadState);
    fn standalone_server(&mut self) -> u8;
    fn set_server_mode(&mut self, mode: i16);
    fn clear_module_change(&mut self);
    /// CSWSMessage::SendServerToPlayerLoadBar_EndStallEvent(1, error).
    fn end_load_bar_stall(&mut self, error: u32);
}

pub fn deal_with_load_game_error<E: LoadError + ?Sized>(e: &mut E, error: u32) {
    e.unload_module();
    let mut st = e.load_state();
    st.error = error;
    st.finished = 1;
    if e.standalone_server() == 2 {
        st.finished = 0;
        st.loading = 0;
        st.kind = 0;
        st.error = 0;
    }
    e.set_load_state(&st);
    e.set_server_mode(0);
    e.clear_module_change();
    e.end_load_bar_stall(error);
}

/// CServerExoAppInternal::ContinueMessageProcessing: 1 while a load is in progress.
pub fn continue_message_processing(state: &LoadState) -> u32 {
    (state.loading == 1) as u32
}

/// A player as the per-player update reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UpdatePlayer {
    pub handle: Handle,
    /// +4.
    pub id: u32,
    /// (a byte: 1 loaded, 2 in the area).
    pub state: u8,
    /// (64 bits): the last update's time.
    pub last: u64,
    /// : the object it was told it controls.
    pub controls: u32,
    pub field_7c: u32,
}

/// What the per-player update calls.
pub trait ClientUpdate {
    fn high_resolution_timer(&mut self) -> u64;
    /// CSWSPlayer::GetGameObject, its id (+4), its AsSWSCreature, the creature's, GetArea.
    fn player_object(&mut self, player: Handle) -> Handle;
    fn object_id(&mut self, object: Handle) -> u32;
    fn as_creature(&mut self, object: Handle) -> Handle;
    fn entering_area(&mut self, creature: Handle) -> u32;
    fn object_area(&mut self, object: Handle) -> Handle;
    /// : the player's game object update.
    fn send_object_update(&mut self, player: Handle);
    /// CSWSMessage::SendServerToPlayerGameObjUpdate_ObjControl(player id, object id).
    fn send_obj_control(&mut self, player: u32, object: u32);
}

/// The minimum time between two updates of a player (0x30d40 µs).
pub const UPDATE_PERIOD: u64 = 200_000;

pub fn update_player<C: ClientUpdate + ?Sized>(c: &mut C, p: &mut UpdatePlayer, force: u32, now: u64) {
    let now = if force == 1 && now == 0 { c.high_resolution_timer() } else { now };
    let mut send = false;
    if p.state == 2 {
        send = true;
    } else if p.state == 1 && p.field_7c == 1 && c.player_object(p.handle) != 0 {
        let object = c.player_object(p.handle);
        let creature = c.as_creature(object);
        if creature != 0 && c.entering_area(creature) != crate::INVALID {
            send = true;
        }
    }
    if !send {
        return;
    }
    if force == 1 || now.wrapping_sub(p.last) >= UPDATE_PERIOD {
        c.send_object_update(p.handle);
        if c.player_object(p.handle) != 0 {
            let object = c.player_object(p.handle);
            let id = c.object_id(object);
            if p.controls != id {
                let object = c.player_object(p.handle);
                if c.object_area(object) != 0 {
                    c.send_obj_control(p.id, id);
                    p.controls = id;
                    p.last = now;
                }
            }
        }
        p.last = now;
    }
    if c.player_object(p.handle) != 0 {
        let object = c.player_object(p.handle);
        let creature = c.as_creature(object);
        if creature != 0 && c.object_area(creature) == 0 && p.controls != crate::INVALID {
            p.controls = crate::INVALID;
            c.send_obj_control(p.id, crate::INVALID);
            p.last = now;
        }
    }
}

pub fn update_client_game_objects<C: ClientUpdate + ?Sized>(c: &mut C, players: &mut [UpdatePlayer], flag: u32) {
    let now = c.high_resolution_timer();
    for p in players {
        update_player(c, p, flag, now);
    }
}

/// What HandleMessage calls.
pub trait Messages {
    fn admin_flag(&mut self, player: u32) -> u32;
    fn player_flag(&mut self, player: u32) -> u32;
    /// CSWSMessage::HandleServerAdminToServerMessage / HandlePlayerToServerMessage(player, data, len).
    fn admin_message(&mut self, player: u32, data: &[u8]);
    fn player_message(&mut self, player: u32, data: &[u8]);
}

pub fn handle_message<M: Messages + ?Sized>(m: &mut M, player: u32, data: &[u8], flag: u32) -> u32 {
    if flag != 0 {
        return 0;
    }
    let head = data.first().copied().unwrap_or(0);
    if head == b's' && m.admin_flag(player) == 1 {
        m.admin_message(player, data);
    }
    if head == b'p' && m.player_flag(player) == 1 {
        m.player_message(player, data);
    }
    1
}

/// The loops' budget in Shutdown (0x100).
pub const SHUTDOWN_BUDGET: i32 = 0x100;
/// The server info's shutdown delay StartServices sets and the warning
/// unit Shutdown divides it by (0x186a0).
pub const SHUTDOWN_DELAY: u64 = 180_000_000;
pub const SHUTDOWN_WARNING_UNIT: u64 = 100_000;

/// What Shutdown reads and calls.
pub trait Shutdown {
    /// The server info's (warn the players before shutting down).
    fn warn_players(&mut self) -> u32;
    /// The shutdown delay.
    fn shutdown_delay(&mut self) -> u64;
    /// The players' entries (0 for an empty node) and their ids.
    fn players(&mut self) -> Vec<Handle>;
    fn admins(&mut self) -> Vec<Handle>;
    fn client_id(&mut self, client: Handle) -> u32;
    /// CSWSMessage::SendServerToPlayerShutDownServer(player id, time).
    fn send_shutdown(&mut self, player: u32, time: u32);
    fn high_resolution_timer(&mut self) -> u64;
}

pub fn shutdown<S: Shutdown + ?Sized>(s: &mut S, announce: u32, keep: u32, notify: &mut Vec<u32>, timer: &mut crate::pause::Countdown) {
    let warn = s.warn_players();
    notify.clear();
    let players = s.players();
    if warn != 0 && announce != 0 {
        for player in players.iter().copied() {
            if player == 0 {
                continue;
            }
            let id = s.client_id(player);
            let time = (s.shutdown_delay() / SHUTDOWN_WARNING_UNIT) as u32;
            s.send_shutdown(id, time);
            notify.push(id);
        }
    } else {
        let mut budget = SHUTDOWN_BUDGET;
        let mut at = 0;
        while at < players.len() {
            budget -= 1;
            if budget <= 0 {
                break;
            }
            let player = players[at];
            if player == 0 {
                at += 1;
            } else if keep != 0 {
                notify.push(s.client_id(player));
                at += 1;
            } else {
                at = 0;
            }
        }
    }
    let admins = s.admins();
    let mut budget = SHUTDOWN_BUDGET;
    let mut at = 0;
    while at < admins.len() {
        budget -= 1;
        if budget <= 0 {
            break;
        }
        let admin = admins[at];
        if admin == 0 {
            at += 1;
        } else if !notify.contains(&s.client_id(admin)) {
            at = 0;
        } else {
            at += 1;
        }
    }
    let now = s.high_resolution_timer();
    let left = if warn != 0 && announce != 0 && !notify.is_empty() { SHUTDOWN_DELAY } else { 1_000_000 };
    crate::pause::set_shutdown_timer(timer, now, left);
}

/// What calls.
pub trait LoadBar {
    /// on the client (the load bar's position).
    fn set_load_bar(&mut self, value: i32);
    /// UpdateScreen(1/30 s, 0, 0).
    fn update_screen(&mut self, seconds: f32);
}

/// : the load bar at base + done / of
/// × span (fild / fidiv / fimul at the FPU's double precision, truncated toward zero by
/// _ftol2), then the screen redrawn for a 30th of a second. 0.
pub fn save_load_bar<B: LoadBar + ?Sized>(b: &mut B, done: i32, of: i32, base: i32, span: i32) -> u32 {
    let value = if of == 0 { 0 } else { ((done as f64 / of as f64) * span as f64) as i32 };
    b.set_load_bar(value.wrapping_add(base));
    b.update_screen(1.0 / 30.0);
    0
}

/// The event LoadModuleFinish queues for the module: its CScriptEvent's type (the word at +0).
pub const EVENT_MODULE_LOAD: u16 = 0x11;
/// The event kind it is queued as.
pub const EVENT_KIND_SCRIPT: u32 = 10;
/// SetFramesPerSecond's text.
pub const FIXED_FRAMES_TEXT: &[u8] = b"30";

/// What CSWSModule::LoadModuleFinish asks of the module and the server, in its order.
pub trait ModuleFinish {
    /// CResGFF::GetTopLevelStruct on the module's resource (+8); the struct is not read again.
    fn top_level_struct(&mut self, module: Handle);
    fn load_state_areas(&mut self) -> u32;
    /// ... its +8, the areas loaded so far.
    fn set_load_state_step(&mut self, step: u32);
    /// CSWSMessage::SendServerToPlayerLoadBar_UpdateStallEvent(value, player).
    fn update_load_bar_stall(&mut self, value: u32, player: u32);
    /// The module's void_return.
    fn module_void_return(&mut self, module: Handle);
    /// `allocator(0x34)` and CScriptEvent::CScriptEvent: 0 when the allocation fails.
    fn new_script_event(&mut self) -> Handle;
    /// The event's type (its +0 word). the engine writes it with no null test.
    fn set_event_type(&mut self, event: Handle, kind: u16);
    /// The module's (its object id).
    fn module_id(&mut self, module: Handle) -> u32;
    /// CServerAIMaster::AddEventDeltaTime(day, time, caller, object, kind, data).
    fn add_event_delta_time(&mut self, day: u32, time: u32, caller: u32, object: u32, kind: u32, event: Handle);
    /// on the AI master (tsl-events' master.rs holds it).
    fn ai_master_step(&mut self);
    /// CRes::Release on the module's resource (+8).
    fn release_module_resource(&mut self, module: Handle);
    /// The module's (loaded) = 1.
    fn set_module_loaded(&mut self, module: Handle);
    /// : the frame rate the command line fixed (0: none).
    fn fixed_frame_rate(&mut self) -> i32;
    /// SetFramesPerSecond of the text.
    fn set_frames_per_second(&mut self, text: &[u8]);
    fn set_frame_rate_globals(&mut self, rate: f32);
}

pub fn load_module_finish<H: ModuleFinish + ?Sized>(h: &mut H, module: Handle) -> u32 {
    h.top_level_struct(module);
    let areas = h.load_state_areas();
    h.set_load_state_step(areas);
    h.update_load_bar_stall(areas, 0xffff_ffff);
    h.module_void_return(module);
    let event = h.new_script_event();
    h.set_event_type(event, EVENT_MODULE_LOAD);
    let id = h.module_id(module);
    h.add_event_delta_time(0, 0, id, id, EVENT_KIND_SCRIPT, event);
    h.ai_master_step();
    h.release_module_resource(module);
    h.set_module_loaded(module);
    let rate = h.fixed_frame_rate();
    if rate != 0 {
        h.set_frames_per_second(FIXED_FRAMES_TEXT);
        h.set_frame_rate_globals(rate as f32);
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host that answers from fields and logs every call by name, as the game's order goes.
    #[derive(Default)]
    pub(crate) struct Script {
        pub state: LoadState,
        pub pause: u8,
        pub mode: i16,
        pub move_to_module: u32,
        pub gui_f4: u32,
        pub creature: Handle,
        pub area: Handle,
        pub not_ready: u32,
        pub autosave: u32,
        pub party_hp: Vec<Option<i16>>,
        pub disk_ok: u32,
        pub conversation: u32,
        pub flag_bc: u32,
        pub flag_c0: u32,
        pub module: Handle,
        pub copy_ok: u32,
        pub start_error: u32,
        pub step_error: u32,
        pub finish_error: u32,
        pub standalone: u8,
        pub pending: Vec<u32>,
        pub shutdown_due: u32,
        pub shutdown_players: u32,
        pub log: Vec<String>,
    }

    impl Script {
        fn note(&mut self, s: impl Into<String>) {
            self.log.push(s.into());
        }
    }

    impl Frame for Script {
        fn quarter_hour(&mut self) {
            self.note("internal");
        }
        fn load_state(&mut self) -> LoadState {
            self.state.clone()
        }
        fn set_load_state(&mut self, state: &LoadState) {
            self.state = state.clone();
            self.note(format!("load state finished {} loading {} kind {}", state.finished, state.loading, state.kind));
        }
        fn active_pause_state(&mut self) -> u8 {
            self.pause
        }
        fn snapshot_time(&mut self, t: Timer) {
            self.note(format!("snapshot {t:?}"));
        }
        fn process_received_frames(&mut self, process: u32) {
            self.note(format!("ProcessReceivedFrames({process})"));
        }
        fn update_status_loop(&mut self) {
            self.note("UpdateStatusLoop");
        }
        fn temp_death_update(&mut self) {
            self.note("TempDeathUpdate");
        }
        fn update_map_data(&mut self) {
            self.note("UpdateMapData");
        }
        fn server_mode(&mut self) -> i16 {
            self.mode
        }
        fn set_server_mode(&mut self, mode: i16) {
            self.mode = mode;
            self.note(format!("server mode {mode}"));
        }
        fn update_state(&mut self) {
            self.note("UpdateState");
        }
        fn update_clients_flag(&mut self) -> u32 {
            7
        }
        fn update_client_game_objects(&mut self, flag: u32) {
            self.note(format!("UpdateClientGameObjects({flag})"));
        }
        fn clear_update_clients_flag(&mut self) {
            self.note("= 0");
        }
        fn move_to_module(&mut self) -> u32 {
            self.move_to_module
        }
        fn clear_move_to_module(&mut self) {
            self.move_to_module = 0;
            self.note("= 0");
        }
        fn gui_f4(&mut self) -> u32 {
            self.gui_f4
        }
        fn set_global_number_zero(&mut self, name: &str) {
            self.note(format!("{name} = 0"));
        }
        fn world_time(&mut self) -> (u32, u32) {
            (12, 3_723_004)
        }
        fn convert_from_time_of_day(&mut self, time: u32) -> [u32; 4] {
            // The world timer's own minutes per hour don't matter here: 60.
            [time / 3_600_000, time / 60_000 % 60, time / 1000 % 60, time % 1000]
        }
        fn module_calendar(&mut self) -> Calendar {
            Calendar { year: 3951, month: 4, day: 9, hour: 17, field_1d8: 0, field_1dc: 0 }
        }
        fn set_move_to_calendar(&mut self, year: u32, month: u8, day: u8, hour: u8, minute: u16, second: u16, ms: u16) {
            self.note(format!("calendar {year} {month} {day} {hour} {minute} {second} {ms}"));
        }
        fn set_move_to_paused_time_of_day(&mut self, time: u32) {
            self.note(format!("paused time of day {time}"));
        }
        fn set_move_to_paused_calendar_day(&mut self, day: u32) {
            self.note(format!("paused calendar day {day}"));
        }
        fn update_party_members(&mut self) {
            self.note("UpdateMembers(0)");
        }
        fn start_new_module(&mut self) {
            self.note("StartNewModule");
        }
        fn player_creature_id(&mut self) -> u32 {
            0x55
        }
        fn creature_by_id(&mut self, _id: u32) -> Handle {
            self.creature
        }
        fn object_area(&mut self, _o: Handle) -> Handle {
            self.area
        }
        fn area_not_ready_to_display(&mut self) -> u32 {
            self.not_ready
        }
        fn autosave_pending(&mut self) -> u32 {
            self.autosave
        }
        fn clear_autosave_pending(&mut self) {
            self.autosave = 0;
            self.note("= 0");
        }
        fn client_party_character(&mut self, slot: u32) -> Handle {
            match self.party_hp.get(slot as usize) {
                Some(Some(_)) => 0x100 + slot,
                _ => 0,
            }
        }
        fn server_creature(&mut self, c: Handle) -> Handle {
            c
        }
        fn current_hit_points(&mut self, c: Handle) -> i16 {
            self.party_hp[(c - 0x100) as usize].unwrap()
        }
        fn save_disk_check(&mut self) -> u32 {
            self.disk_ok
        }
        fn save_autosave(&mut self) {
            self.note("SaveGame(AUTOSAVE)");
        }
        fn gui_conversation(&mut self) -> u32 {
            self.conversation
        }
        fn set_gui_f78(&mut self) {
            self.note("GUI = 1");
        }
        fn fade_in(&mut self) {
            self.note("StartGlobalFade(1, 0.5, 1.0)");
        }
        fn set_can_send_dialog(&mut self, value: u32) {
            self.note(format!("SetCanSendDialog({value})"));
        }
        fn set_global_unpauseable_state(&mut self, value: u32) {
            self.note(format!("SetGlobalUnpauseableState({value})"));
        }
        fn start_area_sounds(&mut self) {
            self.note("StartSounds");
        }
        fn flag_100bc(&mut self) -> u32 {
            self.flag_bc
        }
        fn clear_flag_100bc(&mut self) {
            self.note("= 0");
        }
        fn export_characters(&mut self) {
            self.note("internal");
        }
        fn flag_100c0(&mut self) -> u32 {
            self.flag_c0
        }
        fn clear_flag_100c0(&mut self) {
            self.note("= 0");
        }
        fn send_first_player(&mut self) {
            self.note("internal");
        }
        fn module(&mut self) -> Handle {
            self.module
        }
        fn load_from_save(&mut self) -> u32 {
            1
        }
        fn copy_module_file(&mut self, from: &[u8], to: &[u8], file_type: u16) -> u32 {
            self.note(format!("copy {} -> {} ({file_type:#x})", String::from_utf8_lossy(from), String::from_utf8_lossy(to)));
            self.copy_ok
        }
        fn deal_with_load_game_error(&mut self, code: u32) {
            self.note(format!("DealWithLoadGameError({code})"));
        }
        fn clear_gui_1024(&mut self) {
            self.note("GUI = 0");
        }
        fn new_module(&mut self, name: &[u8], from_saved_state: bool) -> Handle {
            self.note(format!("CSWSModule({}, 0, {})", String::from_utf8_lossy(name), from_saved_state as u32));
            self.module = 0x77;
            0x77
        }
        fn set_module_id_from(&mut self, module: Handle) {
            self.note(format!("= {module:#x}'s id"));
        }
        fn mark_rsv(&mut self, _m: Handle, _name: &[u8]) {
            self.note("module = 1");
        }
        fn load_module_start(&mut self, _m: Handle, _name: &[u8], from_save: u32) -> u32 {
            self.note(format!("LoadModuleStart({from_save})"));
            self.start_error
        }
        fn party_before_area_step(&mut self) {
            self.note("internal");
        }
        fn load_area_step(&mut self, _m: Handle, _step: u32, _areas: u32) -> u32 {
            self.note(format!("internal"));
            self.step_error
        }
        fn load_module_finish(&mut self, _m: Handle) -> u32 {
            self.note("LoadModuleFinish");
            self.finish_error
        }
        fn standalone_server(&mut self) -> u8 {
            self.standalone
        }
        fn clear_module_change(&mut self) {
            self.note("= 0");
        }
        fn end_load_bar_stall(&mut self) {
            self.note("EndStallEvent(1, 0)");
        }
        fn send_server_status(&mut self) {
            self.note("ServerStatus");
        }
        fn send_admin_server_status(&mut self) {
            self.note("AdminServerStatus");
        }
        fn pending_players(&mut self) -> Vec<u32> {
            self.pending.clone()
        }
        fn client_by_id(&mut self, id: u32) -> Handle {
            if id == 0 { 0 } else { id + 0x400 }
        }
        fn send_pending_player(&mut self, _c: Handle) {
            self.note(format!("internal"));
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
            1000
        }
        fn update_shutdown_timer(&mut self, _now: u64) -> u32 {
            self.note("UpdateShutdownTimer");
            self.shutdown_due
        }
        fn shutdown_player_count(&mut self) -> u32 {
            self.shutdown_players
        }
        fn shutdown(&mut self, a: u32, b: u32) {
            self.note(format!("Shutdown({a}, {b})"));
        }
        fn destroy_server(&mut self) {
            self.note("DestroyServer");
        }
        fn tick(&mut self, _now: u64) {
            self.note("internal");
        }
    }

    #[test]
    fn a_running_frame() {
        let mut s = Script { mode: 2, ..Default::default() };
        main_loop(&mut s);
        assert_eq!(
            s.log,
            [
                "internal",
                "snapshot World",
                "snapshot Timestop",
                "snapshot Pause",
                "ProcessReceivedFrames(1)",
                "UpdateStatusLoop",
                "TempDeathUpdate",
                "UpdateMapData",
                "UpdateState",
                "UpdateClientGameObjects(7)",
                "= 0",
                "UpdateShutdownTimer",
                "internal",
            ]
        );
        // Paused by a player: only the pause timer snapshotted; by the module: also the time stop's.
        for (pause, timers) in [(2, vec!["snapshot Pause"]), (1, vec!["snapshot Timestop", "snapshot Pause"])] {
            let mut s = Script { mode: 2, pause, ..Default::default() };
            main_loop(&mut s);
            let got: Vec<&str> = s.log.iter().map(String::as_str).filter(|l| l.starts_with("snapshot")).collect();
            assert_eq!(got, timers, "pause {pause}");
        }
        // Not running yet: no UpdateState.
        let mut s = Script { mode: 1, ..Default::default() };
        main_loop(&mut s);
        assert!(!s.log.iter().any(|l| l == "UpdateState"));
    }

    #[test]
    fn a_module_change_starts_after_the_ai_and_keeps_the_time() {
        let mut s = Script { mode: 2, move_to_module: 1, ..Default::default() };
        main_loop(&mut s);
        let at = s.log.iter().position(|l| l == "= 0").unwrap();
        assert_eq!(
            &s.log[at + 1..at + 12],
            [
                "000_Human_Conf_Active = 0",
                "000_Beast_Conf_Active = 0",
                "000_Droid_Conf_Active = 0",
                // The module's year, month, day and hour; the world time's minutes, seconds, ms.
                "calendar 3951 4 9 17 2 3 4",
                "paused time of day 3723004",
                "paused calendar day 12",
                "UpdateMembers(0)",
                "StartNewModule",
                "= 0",
                "UpdateShutdownTimer",
                "internal",
            ]
        );
        // The GUI's holds it back.
        let mut s = Script { mode: 2, move_to_module: 1, gui_f4: 1, ..Default::default() };
        main_loop(&mut s);
        assert!(!s.log.iter().any(|l| l == "StartNewModule"));
    }

    #[test]
    fn the_autosave_waits_for_the_party_and_the_disk() {
        let up = |hp: Vec<Option<i16>>, disk: u32, conversation: u32| {
            let mut s = Script { mode: 2, creature: 1, area: 1, autosave: 1, party_hp: hp, disk_ok: disk, conversation, ..Default::default() };
            main_loop(&mut s);
            let at = s.log.iter().position(|l| l == "= 0").unwrap();
            s.log[at + 1..s.log.len() - 2].to_vec()
        };
        // Everyone down to 1 hit point or less: nothing but the flag cleared.
        assert_eq!(up(vec![Some(1), None, Some(-3)], 1, 0), ["= 0"]);
        // Someone standing and the disk fine: the autosave.
        assert_eq!(up(vec![Some(1), Some(30)], 1, 0), ["SaveGame(AUTOSAVE)", "= 0"]);
        // The disk check failing: the fade in instead (or the GUI's flag with a conversation up).
        assert_eq!(up(vec![Some(30)], 0, 0), ["StartGlobalFade(1, 0.5, 1.0)", "SetCanSendDialog(1)", "SetGlobalUnpauseableState(0)", "StartSounds", "= 0"]);
        assert_eq!(up(vec![Some(30)], 0, 1)[0], "GUI = 1");
        // The area not ready: the flag stays.
        let mut s = Script { mode: 2, creature: 1, area: 1, not_ready: 1, autosave: 1, party_hp: vec![Some(30)], ..Default::default() };
        main_loop(&mut s);
        assert_eq!(s.autosave, 1);
    }

    #[test]
    fn a_module_loads_one_step_a_frame() {
        let state = LoadState { loading: 1, kind: 1, name: b"201tel".to_vec(), from: b"MODULES:201tel.rim".to_vec(), to: b"CURRENTGAME:201tel.rim".to_vec(), file_type: 0xbba, ..Default::default() };
        let mut s = Script { state, copy_ok: 1, pending: vec![3, 0], ..Default::default() };
        main_loop(&mut s);
        assert_eq!(
            s.log,
            [
                "internal",
                "ProcessReceivedFrames(0)",
                "UpdateStatusLoop",
                "copy MODULES:201tel.rim -> CURRENTGAME:201tel.rim (0xbba)",
                "GUI = 0",
                "CSWSModule(201tel, 0, 0)",
                "= 0x77's id",
                "LoadModuleStart(1)",
                "UpdateShutdownTimer",
                "internal",
            ]
        );
        // LoadModuleStart counted two areas: two frames of steps.
        s.state.areas = 2;
        s.log.clear();
        main_loop(&mut s);
        assert_eq!(s.log[3..5], ["internal", "internal"]);
        s.state.step = 2;
        s.log.clear();
        main_loop(&mut s);
        assert_eq!(
            s.log[3..s.log.len() - 2],
            [
                "LoadModuleFinish",
                "load state finished 1 loading 1 kind 1",
                "server mode 1",
                "= 0",
                "EndStallEvent(1, 0)",
                "ServerStatus",
                "AdminServerStatus",
                "internal",
                "emptied",
            ]
        );
        // Finished: the frames go by with nothing done until the client ends the load.
        s.log.clear();
        main_loop(&mut s);
        assert_eq!(s.log, ["internal", "ProcessReceivedFrames(0)", "UpdateStatusLoop", "UpdateShutdownTimer", "internal"]);
        // A failed copy is load error 5; an .rsv marks the module.
        let state = LoadState { loading: 1, kind: 3, file_type: TYPE_RSV, ..Default::default() };
        let mut s = Script { state, copy_ok: 0, ..Default::default() };
        main_loop(&mut s);
        assert!(s.log.iter().any(|l| l == "DealWithLoadGameError(5)"));
        let state = LoadState { loading: 1, kind: 3, file_type: TYPE_RSV, ..Default::default() };
        let mut s = Script { state, copy_ok: 1, start_error: 9, ..Default::default() };
        main_loop(&mut s);
        assert!(s.log.iter().any(|l| l == "CSWSModule(, 0, 1)") && s.log.iter().any(|l| l == "module = 1") && s.log.iter().any(|l| l == "DealWithLoadGameError(9)"));
        // A save: its step.
        let mut s = Script { state: LoadState { loading: 1, kind: 2, ..Default::default() }, ..Default::default() };
        main_loop(&mut s);
        assert_eq!(s.log[3..5], ["internal", "ClearLogCounters"]);
        // An error stops everything but the net layer.
        let mut s = Script { state: LoadState { loading: 1, kind: 1, error: 4, ..Default::default() }, ..Default::default() };
        main_loop(&mut s);
        assert_eq!(s.log.len(), 5);
        // LoadModuleFinish failing must return immediately without setting server_mode(1) or sending pending players.
        let mut s = Script {
            state: LoadState { loading: 1, kind: 1, areas: 2, step: 2, finished: 0, ..Default::default() },
            finish_error: 7,
            pending: vec![3],
            ..Default::default()
        };
        main_loop(&mut s);
        assert!(s.log.iter().any(|l| l == "DealWithLoadGameError(7)"), "{:?}", s.log);
        assert!(!s.log.iter().any(|l| l == "server mode 1" || l == "EndStallEvent(1, 0)" || l == "emptied"), "{:?}", s.log);
    }

    #[test]
    fn the_shutdown_timer_ends_the_frame() {
        let mut s = Script { mode: 2, shutdown_due: 1, shutdown_players: 2, ..Default::default() };
        main_loop(&mut s);
        assert_eq!(s.log[s.log.len() - 3..], ["UpdateShutdownTimer", "Shutdown(0, 0)", "internal"]);
        let mut s = Script { mode: 2, shutdown_due: 1, ..Default::default() };
        main_loop(&mut s);
        assert_eq!(s.log[s.log.len() - 2], "DestroyServer");
    }

    #[test]
    fn the_per_player_update() {
        #[derive(Default)]
        struct C {
            object: Handle,
            id: u32,
            area: Handle,
            entering: u32,
            log: Vec<String>,
        }
        impl ClientUpdate for C {
            fn high_resolution_timer(&mut self) -> u64 {
                777
            }
            fn player_object(&mut self, _p: Handle) -> Handle {
                self.object
            }
            fn object_id(&mut self, _o: Handle) -> u32 {
                self.id
            }
            fn as_creature(&mut self, o: Handle) -> Handle {
                o
            }
            fn entering_area(&mut self, _c: Handle) -> u32 {
                self.entering
            }
            fn object_area(&mut self, _o: Handle) -> Handle {
                self.area
            }
            fn send_object_update(&mut self, _p: Handle) {
                self.log.push("update".into());
            }
            fn send_obj_control(&mut self, player: u32, object: u32) {
                self.log.push(format!("control {player} {object:#x}"));
            }
        }
        // In the area, 0.2 s after the last update: updated, told it controls its creature.
        let mut c = C { object: 1, id: 0x33, area: 1, ..Default::default() };
        let mut p = UpdatePlayer { handle: 9, id: 2, state: 2, last: 0, controls: crate::INVALID, field_7c: 0 };
        update_player(&mut c, &mut p, 0, 200_000);
        assert_eq!(c.log, ["update", "control 2 0x33"]);
        assert_eq!((p.controls, p.last), (0x33, 200_000));
        // Too soon: nothing.
        update_player(&mut c, &mut p, 0, 300_000);
        assert_eq!(c.log.len(), 2);
        // Forced with no time: the timer's.
        update_player(&mut c, &mut p, 1, 0);
        assert_eq!(p.last, 777);
        // Out of the area: the control dropped.
        c.area = 0;
        update_player(&mut c, &mut p, 0, 900);
        assert_eq!(c.log.last().unwrap(), "control 2 0x7f000000");
        // Loaded but not entering: nothing at all.
        let mut c = C { object: 1, entering: crate::INVALID, ..Default::default() };
        let mut p = UpdatePlayer { state: 1, field_7c: 1, ..Default::default() };
        update_player(&mut c, &mut p, 1, 5);
        assert!(c.log.is_empty());
    }

    struct Down {
        warn: u32,
        players: Vec<Handle>,
        admins: Vec<Handle>,
        sent: Vec<(u32, u32)>,
    }
    impl Shutdown for Down {
        fn warn_players(&mut self) -> u32 {
            self.warn
        }
        fn shutdown_delay(&mut self) -> u64 {
            SHUTDOWN_DELAY
        }
        fn players(&mut self) -> Vec<Handle> {
            self.players.clone()
        }
        fn admins(&mut self) -> Vec<Handle> {
            self.admins.clone()
        }
        fn client_id(&mut self, c: Handle) -> u32 {
            c & 0xff
        }
        fn send_shutdown(&mut self, player: u32, time: u32) {
            self.sent.push((player, time));
        }
        fn high_resolution_timer(&mut self) -> u64 {
            42
        }
    }

    #[test]
    fn shutting_down_warns_and_sets_the_timer() {
        let mut d = Down { warn: 1, players: vec![0x101, 0, 0x102], admins: vec![0x201], sent: vec![] };
        let mut notify = vec![9];
        let mut timer = crate::pause::Countdown::default();
        shutdown(&mut d, 1, 0, &mut notify, &mut timer);
        assert_eq!(d.sent, [(1, 1800), (2, 1800)]);
        assert_eq!(notify, [1, 2]);
        assert_eq!(timer, crate::pause::Countdown { left: SHUTDOWN_DELAY, last: 42 });
        // Without the warning: one second; `keep` takes the ids on.
        let mut d = Down { warn: 0, players: vec![0x101, 0x102], admins: vec![], sent: vec![] };
        shutdown(&mut d, 1, 1, &mut notify, &mut timer);
        assert!(d.sent.is_empty());
        assert_eq!(notify, [1, 2]);
        assert_eq!(timer.left, 1_000_000);
        // Neither: the walk spends its budget, nothing is taken on.
        let mut d = Down { warn: 0, players: vec![0x101], admins: vec![0x201], sent: vec![] };
        shutdown(&mut d, 0, 0, &mut notify, &mut timer);
        assert!(notify.is_empty());
    }

    #[test]
    fn handle_message_routes_by_the_first_byte() {
        struct M(Vec<String>);
        impl Messages for M {
            fn admin_flag(&mut self, p: u32) -> u32 {
                (p == 1) as u32
            }
            fn player_flag(&mut self, _p: u32) -> u32 {
                1
            }
            fn admin_message(&mut self, p: u32, _d: &[u8]) {
                self.0.push(format!("admin {p}"));
            }
            fn player_message(&mut self, p: u32, _d: &[u8]) {
                self.0.push(format!("player {p}"));
            }
        }
        let mut m = M(vec![]);
        assert_eq!(handle_message(&mut m, 1, b"sx", 0), 1);
        assert_eq!(handle_message(&mut m, 2, b"sx", 0), 1);
        assert_eq!(handle_message(&mut m, 2, b"px", 0), 1);
        assert_eq!(handle_message(&mut m, 2, b"px", 1), 0);
        assert_eq!(m.0, ["admin 1", "player 2"]);
    }

    #[test]
    fn the_save_load_bar() {
        struct B(Vec<i32>, Vec<f32>);
        impl LoadBar for B {
            fn set_load_bar(&mut self, v: i32) {
                self.0.push(v);
            }
            fn update_screen(&mut self, s: f32) {
                self.1.push(s);
            }
        }
        let mut b = B(vec![], vec![]);
        save_load_bar(&mut b, 1, 3, 10, 50);
        save_load_bar(&mut b, 2, 3, 10, 50);
        save_load_bar(&mut b, 1, 0, 10, 50);
        assert_eq!(b.0, [26, 43, 10]);
        assert_eq!(b.1, [1.0 / 30.0; 3]);
    }
}

#[cfg(test)]
mod finish_tests {
    use super::*;

    /// A host logging LoadModuleFinish's calls by the engine function each stands for.
    #[derive(Default)]
    struct Finish {
        log: Vec<u32>,
        areas: u32,
        step: u32,
        rate: i32,
        stall: Option<(u32, u32)>,
        queued: Option<(u32, u32, u32, u32, u32, Handle)>,
        event_type: Option<(Handle, u16)>,
        loaded: bool,
        globals: Option<f32>,
    }

    impl ModuleFinish for Finish {
        fn top_level_struct(&mut self, _: Handle) {
            self.log.push(0x0071_89d0);
        }
        fn load_state_areas(&mut self) -> u32 {
            self.areas
        }
        fn set_load_state_step(&mut self, step: u32) {
            self.step = step;
        }
        fn update_load_bar_stall(&mut self, value: u32, player: u32) {
            self.log.extend([0x0051_c2e0, 0x0063_7270]);
            self.stall = Some((value, player));
        }
        fn module_void_return(&mut self, _: Handle) {
            self.log.push(0x0062_3320);
        }
        fn new_script_event(&mut self) -> Handle {
            self.log.extend([0x0091_9723, 0x005e_1a60]);
            0x5000
        }
        fn set_event_type(&mut self, event: Handle, kind: u16) {
            self.event_type = Some((event, kind));
        }
        fn module_id(&mut self, _: Handle) -> u32 {
            0x7f00_0042
        }
        fn add_event_delta_time(&mut self, day: u32, time: u32, caller: u32, object: u32, kind: u32, event: Handle) {
            self.log.extend([0x0051_c280, 0x0051_e170]);
            self.queued = Some((day, time, caller, object, kind, event));
        }
        fn ai_master_step(&mut self) {
            self.log.extend([0x0051_c280, 0x0051_f920]);
        }
        fn release_module_resource(&mut self, _: Handle) {
            self.log.push(0x0071_12b0);
        }
        fn set_module_loaded(&mut self, _: Handle) {
            self.loaded = true;
        }
        fn fixed_frame_rate(&mut self) -> i32 {
            self.rate
        }
        fn set_frames_per_second(&mut self, text: &[u8]) {
            assert_eq!(text, b"30");
            self.log.push(0x0078_01a0);
        }
        fn set_frame_rate_globals(&mut self, rate: f32) {
            self.globals = Some(rate);
        }
    }

    #[test]
    fn the_finish_queues_the_module_load_event() {
        let mut f = Finish { areas: 3, ..Default::default() };
        assert_eq!(load_module_finish(&mut f, 0x100), 0);
        assert_eq!((f.step, f.stall), (3, Some((3, 0xffff_ffff))));
        assert_eq!(f.event_type, Some((0x5000, 0x11)));
        assert_eq!(f.queued, Some((0, 0, 0x7f00_0042, 0x7f00_0042, 10, 0x5000)));
        assert!(f.loaded && f.globals.is_none());
        let mut f = Finish { rate: 45, ..Default::default() };
        load_module_finish(&mut f, 0x100);
        assert_eq!(f.globals, Some(45.0));
    }

}
