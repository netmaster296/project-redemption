//! The save orchestration (DoModuleEnterSaveCleanup, AutoSaveOnEnteringModule
//! DoPCAutosave) and the module's state saved, the players' pifo
//! and LoadModule (tsl-module's `load`) are other
//! packages' lifts: here they are calls.

use crate::forwarders::Handle;

/// The resource types StartNewModule looks for the module as (.mod, .rim).
pub const TYPE_MOD: u16 = 0x7db;
pub const TYPE_RIM: u16 = 0xbba;

/// What StartNewModule calls.
pub trait StartModule {
    fn module_change(&mut self) -> u32;
    fn set_module_change(&mut self, value: u32);
    fn set_pifo_ok(&mut self, value: u32);
    /// CClientExoApp::GetNextLoadScreenHintSTRREF(module, 0) and SetLoadScreenHint(it).
    fn next_load_screen_hint(&mut self, module: &[u8]) -> u32;
    fn set_load_screen_hint(&mut self, strref: u32);
    /// SetLoadScreenHintUpdateTimer(0), SetCanSendDialog(0), the in-game GUI's
    /// SetGlobalDialogState(0) and CloseDialog, CExoSound::StopAllOneShots,
    /// CClientExoApp::PlayLoadModuleMovies.
    fn set_load_screen_hint_update_timer(&mut self, value: u32);
    fn set_can_send_dialog(&mut self, value: u32);
    fn set_global_dialog_state(&mut self, value: u32);
    fn close_dialog(&mut self);
    fn stop_all_one_shots(&mut self);
    fn play_load_module_movies(&mut self);
    fn add_modules_directory(&mut self);
    fn remove_modules_directory(&mut self);
    /// CExoResMan::Exists(CResRef(module), type, 0).
    fn exists(&mut self, module: &[u8], resource_type: u16) -> bool;
    /// (the save orchestration's).
    fn run_area_exit_script(&mut self);
    /// (the players' pifo.ifo; areas/tables' lift) and (the module's
    /// state saved; tsl-module's): 0 stops the change.
    fn save_players_pifo(&mut self) -> u32;
    fn save_module_state(&mut self) -> u32;
    /// `operator new(0x54)` and C2DA(CResRef("modulesave"), 0), then Load2DArray: the table,
    /// None when the allocation failed or it didn't load (a table that didn't load is deleted).
    fn load_modulesave(&mut self) -> Option<Handle>;
    /// The table's deleting destructor.
    fn delete_table(&mut self, table: Handle);
    /// DoModuleEnterSaveCleanup(module, table), AutoSaveOnEnteringModule(module, table),
    /// DoPCAutosave(module, table) (the save orchestration's; the table 0 for none).
    fn module_enter_save_cleanup(&mut self, module: &[u8], table: Handle);
    fn autosave_on_entering_module(&mut self, module: &[u8], table: Handle) -> u32;
    fn pc_autosave(&mut self, module: &[u8], table: Handle);
    /// CServerExoAppInternal::GetModule.
    fn has_module(&mut self) -> bool;
    /// CServerExoAppInternal::ExecuteLoadModule(module).
    fn execute_load_module(&mut self, module: &[u8]) -> u32;
}

pub fn start_new_module<S: StartModule + ?Sized>(s: &mut S, module: &[u8]) -> u32 {
    if s.module_change() == 1 {
        return 0;
    }
    s.add_modules_directory();
    if !s.exists(module, TYPE_MOD) && !s.exists(module, TYPE_RIM) {
        s.remove_modules_directory();
        return 0;
    }
    s.remove_modules_directory();
    let hint = s.next_load_screen_hint(module);
    s.set_load_screen_hint(hint);
    s.set_load_screen_hint_update_timer(0);
    s.set_can_send_dialog(0);
    s.set_global_dialog_state(0);
    s.close_dialog();
    s.stop_all_one_shots();
    s.play_load_module_movies();
    s.set_module_change(1);
    s.set_pifo_ok(1);
    s.run_area_exit_script();
    if s.save_players_pifo() == 0 {
        s.set_pifo_ok(0);
        s.set_module_change(0);
        return 0;
    }
    if s.save_module_state() == 0 {
        s.set_pifo_ok(0);
        s.set_module_change(0);
        return 0;
    }
    let table = s.load_modulesave().unwrap_or(0);
    s.module_enter_save_cleanup(module, table);
    if s.has_module() && (table == 0 || s.autosave_on_entering_module(module, table) != 0) {
        s.pc_autosave(module, table);
    }
    if table != 0 {
        s.delete_table(table);
    }
    let loaded = s.execute_load_module(module);
    if loaded == 0 {
        s.set_module_change(0);
    }
    loaded
}

/// What ExecuteLoadModule calls.
pub trait ExecuteLoad {
    /// GetModule's (its resource name), None without a module.
    fn module_name(&mut self) -> Option<Vec<u8>>;
    /// ClearLogCounters(text).
    fn clear_log_counters(&mut self, text: &[u8]);
    fn send_start_new_module(&mut self);
    fn clear_input_events(&mut self);
    fn clear_module_globals(&mut self);
    fn reset_drive_acceleration(&mut self);
    /// The client's world timer, then the server's: PauseWorldTimer each, then SetSnapshotTime
    /// each.
    fn pause_client_timer(&mut self);
    fn pause_server_timer(&mut self);
    fn snapshot_client_timer(&mut self);
    fn snapshot_server_timer(&mut self);
    /// CClientExoApp::DisableInput.
    fn disable_input(&mut self);
    /// CServerExoAppInternal::LoadModule(module, 0) (tsl-module's `load_module`).
    fn load_module(&mut self, module: &[u8]) -> u32;
}

pub fn execute_load_module<E: ExecuteLoad + ?Sized>(e: &mut E, module: &[u8]) -> u32 {
    match e.module_name() {
        Some(name) if name.first().is_some_and(|&b| b != 0) => e.clear_log_counters(&name),
        _ => e.clear_log_counters(b""),
    }
    e.send_start_new_module();
    e.clear_input_events();
    e.clear_module_globals();
    e.reset_drive_acceleration();
    e.pause_client_timer();
    e.pause_server_timer();
    e.snapshot_client_timer();
    e.snapshot_server_timer();
    e.disable_input();
    e.load_module(module)
}

/// The character load kinds LoadCharacterStart knows (its first argument).
pub mod kind {
    /// A server character (CSWSPlayer::LoadServerCharacter).
    pub const SERVER: u8 = 2;
    /// The IFO's character by the number in the resref.
    pub const IFO_NUMBERED: u8 = 0xe;
    /// The IFO's character, then CreateParty.
    pub const IFO: u8 = 0xf;
    /// A server vault character.
    pub const VAULT: u8 = 0x11;
    /// A local character (the data written to TEMP:temp_char.bic).
    pub const LOCAL: u8 = 1;
    pub const LOCAL_13: u8 = 0x13;
}

/// What LoadCharacterStart calls.
pub trait CharacterStart {
    /// CServerExoApp::GetModule (read first) and its (a saved state).
    fn module(&mut self) -> Handle;
    fn module_saved_state(&mut self, module: Handle) -> u32;
    /// CSWSPlayer::GetGameObject.
    fn player_object(&mut self, player: Handle) -> Handle;
    /// CSWSPlayer::LoadServerCharacter(resref), LoadCharacterFromIFO(index, a, b),
    /// LoadLocalCharacter.
    fn load_server_character(&mut self, player: Handle, resref: [u8; 16]);
    fn load_character_from_ifo(&mut self, player: Handle, index: u32, a: u32, b: u32);
    fn load_local_character(&mut self, player: Handle);
    /// CSWSPlayer::GetPlayerName.
    fn player_name(&mut self, player: Handle) -> Vec<u8>;
    /// The SERVERVAULT: folders : how many
    /// are named as the player (CExoArrayList<CExoString>::count).
    fn vault_folders_named(&mut self, name: &[u8]) -> u32;
    fn add_resource_directory(&mut self, folder: &[u8]);
    fn remove_resource_directory(&mut self, folder: &[u8]);
    /// The player's written (a byte).
    fn set_player_64(&mut self, player: Handle, value: u8);
    /// CSWPartyTable::CreateParty.
    fn create_party(&mut self);
    /// `allocator(4)` and CExoFile("TEMP:temp_char", 0x7df, "wb") (None when the allocation
    /// fails), FileOpened, the write, the file deleted.
    fn open_temp_character(&mut self) -> Option<Handle>;
    fn file_opened(&mut self, file: Handle) -> bool;
    fn write_file(&mut self, file: Handle, data: u32, size: u32);
    fn delete_file(&mut self, file: Handle);
    /// CExoResMan::CleanDirectory("TEMP:", 0, 0).
    fn clean_temp(&mut self);
    /// on the module: the player's slot in the saved state's player list
    /// -1 for none.
    fn module_player_slot(&mut self, module: Handle, player: Handle) -> u32;
    /// The player's written.
    fn set_player_slot(&mut self, player: Handle, slot: u32);
    fn send_player_slot(&mut self, player: Handle);
    fn character_in(&mut self, player: Handle, from_ifo: u32);
}

/// "SERVERVAULT:%s" and "TEMP:".
pub const VAULT_FORMAT: &str = "SERVERVAULT:";
pub const TEMP: &[u8] = b"TEMP:";

pub fn load_character_start<C: CharacterStart + ?Sized>(c: &mut C, k: u8, player: Handle, resref: [u8; 16], data: u32, size: u32) -> u32 {
    let module = c.module();
    match k {
        kind::SERVER => {
            if c.player_object(player) == 0 {
                c.load_server_character(player, resref);
            }
        }
        kind::IFO_NUMBERED => {
            if c.player_object(player) == 0 {
                let text = resref_text(&resref);
                // CExoString::AsINT is atoi; an empty buffer is 0.
                let index = if text.is_empty() { 0 } else { atoi(&text) as u32 };
                c.load_character_from_ifo(player, index, 0, 1);
            }
        }
        kind::VAULT => {
            if c.player_object(player) == 0 {
                let name = c.player_name(player);
                if c.vault_folders_named(&name) != 0 {
                    let mut folder = VAULT_FORMAT.as_bytes().to_vec();
                    folder.extend_from_slice(&name);
                    c.add_resource_directory(&folder);
                    c.load_server_character(player, resref);
                    c.set_player_64(player, 4);
                    c.remove_resource_directory(&folder);
                }
            }
        }
        kind::IFO => {
            c.load_character_from_ifo(player, u32::MAX, 1, 1);
            c.create_party();
        }
        _ => {
            if c.player_object(player) == 0 {
                let Some(file) = c.open_temp_character() else { return 0 };
                if !c.file_opened(file) {
                    c.delete_file(file);
                    return 0;
                }
                c.write_file(file, data, size);
                c.delete_file(file);
                c.add_resource_directory(TEMP);
                if k == kind::LOCAL || k == kind::LOCAL_13 {
                    c.load_local_character(player);
                }
                c.remove_resource_directory(TEMP);
                c.clean_temp();
                c.create_party();
            }
        }
    }
    if k != kind::IFO && c.module_saved_state(module) != 0 && k != kind::IFO_NUMBERED {
        let slot = c.module_player_slot(module, player);
        if slot != u32::MAX {
            c.set_player_slot(player, slot);
            c.send_player_slot(player);
        } else {
            c.character_in(player, 0);
        }
    } else {
        c.character_in(player, 0);
    }
    1
}

/// A CResRef's text (CResRef::CopyToString: up to 16 bytes, to the first NUL).
fn resref_text(r: &[u8; 16]) -> Vec<u8> {
    r.iter().copied().take_while(|&b| b != 0).collect()
}

/// The CRT's atoi: optional spaces, a sign, digits.
fn atoi(s: &[u8]) -> i32 {
    let mut i = 0;
    while i < s.len() && matches!(s[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
        i += 1;
    }
    let mut negative = false;
    if i < s.len() && (s[i] == b'-' || s[i] == b'+') {
        negative = s[i] == b'-';
        i += 1;
    }
    let mut v: i32 = 0;
    while i < s.len() && s[i].is_ascii_digit() {
        v = v.wrapping_mul(10).wrapping_add((s[i] - b'0') as i32);
        i += 1;
    }
    if negative { v.wrapping_neg() } else { v }
}

/// The script event kinds posts to the module (the CScriptEvent's type word).
pub const EVENT_CLIENT_ENTER: u16 = 0xe;
pub const EVENT_PLAYER_DYING: u16 = 0xa;
/// The AI master's script-event kind.
pub const SCRIPT_EVENT: u32 = 10;

/// What calls.
pub trait CharacterIn {
    /// CServerExoApp::GetModule (read first) and its id.
    fn module(&mut self) -> Handle;
    fn module_id(&mut self, module: Handle) -> u32;
    /// `operator new(0x34)` and CScriptEvent (0 when it fails); its type word written;
    /// CSWCCMessageData::SetObjectID(0, id).
    fn new_event(&mut self) -> Handle;
    fn set_event_type(&mut self, event: Handle, kind: u16);
    fn set_event_object(&mut self, event: Handle, id: u32);
    fn player_loaded(&mut self, player: Handle);
    /// The player's (its slot in a saved state, -1 none), +4 (its id), (its
    /// character's id).
    fn player_slot(&mut self, player: Handle) -> u32;
    fn player_id(&mut self, player: Handle) -> u32;
    fn player_character_id(&mut self, player: Handle) -> u32;
    /// CSWSPlayer::GetGameObject; the object's deleting destructor.
    fn player_object(&mut self, player: Handle) -> Handle;
    fn delete_object(&mut self, object: Handle);
    /// CSWSPlayer::LoadCharacterFromIFO(slot, 1, 1).
    fn load_character_from_ifo(&mut self, player: Handle, slot: u32);
    fn as_creature(&mut self, object: Handle) -> Handle;
    fn creature_dead(&mut self, creature: Handle) -> u32;
    fn creature_party_member(&mut self, creature: Handle) -> u32;
    fn current_hit_points(&mut self, creature: Handle) -> i16;
    fn object_id(&mut self, object: Handle) -> u32;
    /// GetSWSMessage, the player list's entries.
    fn message(&mut self) -> Handle;
    fn players(&mut self) -> Vec<(Handle, u32, u32)>;
    /// on the message: a player told of the creature.
    fn send_creature_to(&mut self, message: Handle, player_id: u32, creature_id: u32);
    /// CServerAIMaster::AddEventDeltaTime(0, 0, caller, object, 10, event).
    fn add_event(&mut self, caller: u32, object: u32, event: Handle);
    fn creature_by_id(&mut self, id: u32) -> Handle;
    fn creature_appearance(&mut self, creature: Handle) -> u16;
    fn normal_head(&mut self, appearance: u16) -> u32;
    fn area_load_head(&mut self, module: Handle, head: u32);
}

pub fn character_in<C: CharacterIn + ?Sized>(c: &mut C, player: Handle, from_ifo: u32) -> u32 {
    let module = c.module();
    let enter = if module != 0 { c.new_event() } else { 0 };
    let mut dying = 0;
    c.player_loaded(player);
    if from_ifo != 0 && c.player_slot(player) != u32::MAX {
        let object = c.player_object(player);
        if object != 0 {
            c.delete_object(object);
        }
        let slot = c.player_slot(player);
        c.load_character_from_ifo(player, slot);
    }
    if enter != 0 {
        c.set_event_type(enter, EVENT_CLIENT_ENTER);
    }
    if c.player_object(player) != 0 {
        let object = c.player_object(player);
        let creature = c.as_creature(object);
        let down = if creature == 0 {
            false
        } else if c.creature_dead(creature) == 1 {
            true
        } else {
            c.creature_party_member(creature) != 0 && c.current_hit_points(creature) <= 0
        };
        if down && module != 0 {
            dying = c.new_event();
            if dying != 0 {
                c.set_event_type(dying, EVENT_PLAYER_DYING);
            }
        }
        if enter != 0 {
            let object = c.player_object(player);
            let id = c.object_id(object);
            c.set_event_object(enter, id);
        }
        if creature != 0 {
            let message = c.message();
            let object = c.player_object(player);
            let creature = c.as_creature(object);
            if creature != 0 {
                for (p, field_48, player_id) in c.players() {
                    if p != 0 && field_48 != 0 && message != 0 {
                        let creature_id = c.object_id(creature);
                        c.send_creature_to(message, player_id, creature_id);
                    }
                }
            }
        }
    } else if enter != 0 {
        c.set_event_object(enter, crate::INVALID);
    }
    if module == 0 {
        return 1;
    }
    let module_id = c.module_id(module);
    let player_id = c.player_id(player);
    if enter != 0 {
        c.add_event(player_id, module_id, enter);
    }
    if dying != 0 {
        let module_id = c.module_id(module);
        let object = c.player_object(player);
        if object != 0 {
            let id = c.object_id(object);
            c.add_event(id, module_id, dying);
        }
    }
    let character = c.player_character_id(player);
    let creature = c.creature_by_id(character);
    if creature != 0 {
        let appearance = c.creature_appearance(creature);
        let head = c.normal_head(appearance);
        c.area_load_head(module, head);
    }
    1
}

pub trait PlayerSlot {
    /// CServerExoApp::GetModule's : the saved state's next free player slot, -1 none.
    fn module_free_slot(&mut self) -> u32;
    fn set_player_slot(&mut self, player: Handle, slot: u32);
    fn character_in(&mut self, player: Handle, from_ifo: u32);
    /// on the player, then on
    /// the message: the player's slot sent.
    fn player_slot_parts(&mut self, player: Handle) -> (u8, u32, u32, u32);
    fn send_player_slot_parts(&mut self, player: Handle, parts: (u8, u32, u32, u32));
    /// The player's byte read / written, its id; / on the
    /// message.
    fn player_state(&mut self, player: Handle) -> u8;
    fn set_player_state(&mut self, player: Handle, state: u8);
    fn player_id(&mut self, player: Handle) -> u32;
    fn send_player_loaded(&mut self, id: u32);
    fn send_player_loaded_2(&mut self, id: u32);
}

pub fn take_free_slot<P: PlayerSlot + ?Sized>(p: &mut P, player: Handle) -> u32 {
    let slot = p.module_free_slot();
    if slot == u32::MAX {
        return 0;
    }
    p.set_player_slot(player, slot);
    p.character_in(player, 1);
    1
}

pub fn send_slot<P: PlayerSlot + ?Sized>(p: &mut P, player: Handle) -> u32 {
    let parts = p.player_slot_parts(player);
    p.send_player_slot_parts(player, parts);
    1
}

pub fn player_loaded<P: PlayerSlot + ?Sized>(p: &mut P, player: Handle) -> u32 {
    if p.player_state(player) != 1 {
        p.set_player_state(player, 1);
        let id = p.player_id(player);
        p.send_player_loaded(id);
        let id = p.player_id(player);
        p.send_player_loaded_2(id);
    }
    1
}

/// What calls.
pub trait ExportCharacters {
    /// The players, head first, with their byte.
    fn players(&mut self) -> Vec<(Handle, u8)>;
    /// CSWSMessage::SendServerToPlayerModule_ExportReply(player), CSWSPlayer::SaveServerCharacter.
    fn export_reply(&mut self, player: Handle);
    fn save_server_character(&mut self, player: Handle);
}

/// : each player by its : 1 gets the export reply, 3 and 4
/// their server character saved, the rest nothing. 1.
pub fn export_characters<E: ExportCharacters + ?Sized>(e: &mut E) -> u32 {
    for (player, state) in e.players() {
        match state {
            1 => e.export_reply(player),
            3 | 4 => e.save_server_character(player),
            _ => {}
        }
    }
    1
}

pub const STRING_240: u32 = 0x240;

/// copy (CExoString's copy constructor: the text up to its NUL, as the buffer
/// holds it).
pub fn string_240(at_240: &[u8]) -> Vec<u8> {
    at_240.to_vec()
}

/// The message object's calls the three one-line helpers make (CServerExoApp::GetSWSMessage,
/// then the function on it).
pub trait ModuleMessages {
    /// : the clients told a module change starts.
    fn send_start_new_module(&mut self);
    fn send_module_ready(&mut self, arg: u32);
    /// : the clients told what is loading (LoadModule's).
    fn send_load_kind(&mut self, kind: u32);
}

pub fn start_start_new_module<M: ModuleMessages + ?Sized>(m: &mut M) -> u32 {
    m.send_start_new_module();
    1
}

pub fn send_module_ready<M: ModuleMessages + ?Sized>(m: &mut M, arg: u32) -> u32 {
    m.send_module_ready(arg);
    1
}

pub fn send_load_kind<M: ModuleMessages + ?Sized>(m: &mut M, kind: u32) {
    m.send_load_kind(kind);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atoi_is_the_crts() {
        assert_eq!(atoi(b"12"), 12);
        assert_eq!(atoi(b"  -7x"), -7);
        assert_eq!(atoi(b"abc"), 0);
        assert_eq!(resref_text(b"3\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"), b"3");
    }

    #[derive(Default)]
    struct Start {
        change: u32,
        files: Vec<u16>,
        pifo: u32,
        state: u32,
        table: Option<Handle>,
        module: bool,
        autosave: u32,
        log: Vec<String>,
    }
    impl StartModule for Start {
        fn module_change(&mut self) -> u32 {
            self.change
        }
        fn set_module_change(&mut self, v: u32) {
            self.change = v;
            self.log.push(format!("change = {v}"));
        }
        fn set_pifo_ok(&mut self, v: u32) {
            self.log.push(format!("pifo_ok = {v}"));
        }
        fn next_load_screen_hint(&mut self, _m: &[u8]) -> u32 {
            42
        }
        fn set_load_screen_hint(&mut self, s: u32) {
            self.log.push(format!("hint {s}"));
        }
        fn set_load_screen_hint_update_timer(&mut self, _v: u32) {}
        fn set_can_send_dialog(&mut self, _v: u32) {}
        fn set_global_dialog_state(&mut self, _v: u32) {}
        fn close_dialog(&mut self) {}
        fn stop_all_one_shots(&mut self) {}
        fn play_load_module_movies(&mut self) {
            self.log.push("movies".into());
        }
        fn add_modules_directory(&mut self) {
            self.log.push("MODULES: added".into());
        }
        fn remove_modules_directory(&mut self) {
            self.log.push("MODULES: removed".into());
        }
        fn exists(&mut self, _m: &[u8], t: u16) -> bool {
            self.log.push(format!("exists {t:#x}"));
            self.files.contains(&t)
        }
        fn run_area_exit_script(&mut self) {
            self.log.push("internal".into());
        }
        fn save_players_pifo(&mut self) -> u32 {
            self.log.push("pifo".into());
            self.pifo
        }
        fn save_module_state(&mut self) -> u32 {
            self.log.push("module state".into());
            self.state
        }
        fn load_modulesave(&mut self) -> Option<Handle> {
            self.table
        }
        fn delete_table(&mut self, t: Handle) {
            self.log.push(format!("table {t:#x} deleted"));
        }
        fn module_enter_save_cleanup(&mut self, _m: &[u8], t: Handle) {
            self.log.push(format!("cleanup {t:#x}"));
        }
        fn autosave_on_entering_module(&mut self, _m: &[u8], _t: Handle) -> u32 {
            self.autosave
        }
        fn pc_autosave(&mut self, _m: &[u8], t: Handle) {
            self.log.push(format!("DoPCAutosave {t:#x}"));
        }
        fn has_module(&mut self) -> bool {
            self.module
        }
        fn execute_load_module(&mut self, m: &[u8]) -> u32 {
            self.log.push(format!("ExecuteLoadModule {}", String::from_utf8_lossy(m)));
            1
        }
    }

    #[test]
    fn a_module_change_is_checked_saved_and_started() {
        let mut s = Start { change: 1, ..Default::default() };
        assert_eq!(start_new_module(&mut s, b"202tel"), 0);
        assert!(s.log.is_empty());
        // Missing module returns 0 BEFORE touching dialogs, audio, or load movies.
        let mut s = Start { files: vec![], ..Default::default() };
        assert_eq!(start_new_module(&mut s, b"nowhere"), 0);
        assert_eq!(s.log, ["MODULES: added", "exists 0x7db", "exists 0xbba", "MODULES: removed"]);
        assert_eq!(s.change, 0);
        let mut s = Start { files: vec![TYPE_RIM], pifo: 1, state: 1, table: Some(0x54), module: true, autosave: 0, ..Default::default() };
        assert_eq!(start_new_module(&mut s, b"202tel"), 1);
        assert_eq!(
            s.log,
            [
                "MODULES: added", "exists 0x7db", "exists 0xbba", "MODULES: removed",
                "hint 42", "movies", "change = 1", "pifo_ok = 1", "internal", "pifo", "module state",
                "cleanup 0x54", "table 0x54 deleted", "ExecuteLoadModule 202tel",
            ]
        );
        // Without the table the autosave isn't asked; with it and a yes, it runs.
        let mut s = Start { files: vec![TYPE_MOD], pifo: 1, state: 1, table: None, module: true, ..Default::default() };
        start_new_module(&mut s, b"m");
        assert!(s.log.iter().any(|l| l == "DoPCAutosave 0x0"));
        let mut s = Start { files: vec![TYPE_MOD], pifo: 1, state: 1, table: Some(5), module: true, autosave: 1, ..Default::default() };
        start_new_module(&mut s, b"m");
        assert!(s.log.iter().any(|l| l == "DoPCAutosave 0x5"));
        // Failing pifo or module state resets BOTH pifo_ok and module_change so transitions never soft-lock.
        let mut s = Start { files: vec![TYPE_MOD], pifo: 0, ..Default::default() };
        assert_eq!(start_new_module(&mut s, b"m"), 0);
        assert_eq!(s.change, 0);
        assert!(s.log.ends_with(&["pifo_ok = 0".to_string(), "change = 0".to_string()]), "{:?}", s.log);
        let mut s = Start { files: vec![TYPE_MOD], pifo: 1, state: 0, ..Default::default() };
        assert_eq!(start_new_module(&mut s, b"m"), 0);
        assert_eq!(s.change, 0);
    }

}
