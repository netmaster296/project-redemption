//! The server's side of its client: the
//! player the per-player update keeps (the CSWSPlayer fields the scheduler reads and writes), the
//! link its frames go through (client_link.rs) and the creatures' trailer flags.
//!
//! Everything is off until `Runner::enable_client_updates`: without it `Server::client` is None
//! nothing here runs and no frame of the simulation changes.
//!
//! Log lines (`take_log`): `client update:...`, one per decision that is not per-frame (on, each
//! 5/2, each 3/8 and clear, each arrival, the first reply of each kind the server gets), the
//! link's own (`client: frame check:...` every 10 s of game time with `TSL_CLIENT_CHECK=1`
//! `client: frames:...`), and the tallies on request (`Tally::line`).

pub mod appearance;
pub mod create;
pub mod creature_now;
pub mod visit;

use std::collections::{BTreeMap, HashMap};

use tsl_app::forwarders::Handle;
use tsl_app::mainloop::{ClientUpdate, UpdatePlayer};
use tsl_net::ids::{OBJECT_INVALID, PlayerId};
use tsl_net::schedule::compare::CreatureLuo;
use tsl_net::stages::Luo;
use tsl_session::owner::{Outbound, Owner};
use tsl_world::ObjectId;

use crate::client_link::Link;
use crate::script::Runner;
use crate::server::Server;

/// Where the high-resolution timer's reading starts: the world clock's microseconds counted from
/// one update period before the clock's start. the game's timer counts from the machine's start
/// so its first reading is far past CSWSPlayer's of 0 and updates a new player
/// at once; counted from the clock's own 0 the first update would wait up to 200 ms.
pub const TIMER_BASE: u64 = tsl_app::mainloop::UPDATE_PERIOD;

/// The high-resolution timer's reading now (CExoTimers::GetHighResolutionTimer, which
/// UpdateClientGameObjects reads once a frame): `TIMER_BASE` plus `ClientState::real_us`
/// the frames' own time counted from the world timer's snapshot when client updates came on, which
/// a pause does not stop; the world timer's snapshot without client updates.
pub fn timer_now(server: &Server) -> u64 {
    server.client.as_ref().map_or(server.clock.snapshot, |c| c.real_us) + TIMER_BASE
}

pub fn set_fade(runner: &mut Runner, id: u32, which: tsl_objects::object::Fade, value: u32) {
    use tsl_objects::object::Fade;
    let (name, luo_at, object_at) = match which {
        Fade::Out => ("SetFadeOutTime", 0x15c, 0x238),
        Fade::F230 => ("internal", 0x154, 0x230),
        Fade::F234 => ("internal", 0x158, 0x234),
    };
    let held = runner.server.client.as_mut().and_then(|c| c.player.luos.iter_mut().find(|l| l.luo.id == id));
    let line = if let Some(l) = held {
        match which {
            Fade::Out => (l.luo.dword_15c, l.values.d15c) = (value, value),
            Fade::F230 => (l.luo.dword_154, l.values.d154) = (value, value),
            Fade::F234 => (l.luo.dword_158, l.values.d158) = (value, value),
        }
        format!("client update: {name}({value}) on {id:#x}: the player's LUO's +{luo_at:#x}")
    } else {
        let slot = match which {
            Fade::F230 => 0,
            Fade::F234 => 1,
            Fade::Out => 2,
        };
        runner.server.state_mut(id).fade[slot] = value;
        format!("client update: {name}({value}) on {id:#x}: the object's +{object_at:#x} (the player has no LUO for it)")
    };
    if let Some(c) = runner.server.client.as_mut() {
        c.note(line);
    }
}

/// A server frame's time passes on the high-resolution timer (`Runner::frame` and
/// `Runner::frame_paused`, before MainLoop): real time, the frame's whole `elapsed_us`, paused or
/// not (the world timer moves only in a running frame, at its rate).
pub fn real_time_passes(runner: &mut Runner, elapsed_us: u64) {
    if let Some(c) = runner.server.client.as_mut() {
        c.real_us += elapsed_us;
    }
}

/// The most lines the log keeps for a caller that never takes them (the oldest go first).
pub const KEEP: usize = 4000;

/// One last-update object (CLastUpdateObject, 0x3a0 bytes) in the player's list : what the
/// player was last told of one object.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SimLuo {
    pub luo: Luo,
    pub values: CreatureLuo,
    pub visited: bool,
    pub head: appearance::LuoHead,
    /// Last `State::attack_round_serial` sent in a 'U' 0x4 attack block for this creature (R2-28).
    pub attack_round_serial: u64,
}

/// One of the player's objects that only `ClearPlayerOnDestroyGame` touches in this wave: none of
/// its contents is modelled yet (the sheet's, inventory's and party's stages are later waves'),
/// only how many times it was deleted and made again, so a test and the log can see the clear.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Slot {
    /// ClearPlayerOnDestroyGame's renewals so far.
    pub renewed: u32,
}

/// Player 0's CSWSPlayer as the per-player update and UnloadModule use it.
#[derive(Clone, Debug, PartialEq)]
pub struct SimPlayer {
    pub update: UpdatePlayer,
    pub luos: Vec<SimLuo>,
    /// : the player-update object (a CExoLinkedList of DWORDs, 4 bytes).
    pub puo_10: Slot,
    pub object_4c: Slot,
    /// : the character sheet (CSWSPlayerCharSheetGUI, 0x10 bytes).
    pub sheet_50: Slot,
    /// : the inventory store (8 bytes, ClearPlayerOnDestroyGame first runs
    /// CSWSPlayerLUOInventory::ClearContainer when the store's first DWORD is set).
    pub store_54: Slot,
    pub object_58: Slot,
}

impl Default for SimPlayer {
    fn default() -> SimPlayer {
        SimPlayer::new()
    }
}

impl SimPlayer {
    pub fn new() -> SimPlayer {
        SimPlayer {
            update: UpdatePlayer { handle: 0, id: PlayerId::HOST.0, state: 2, last: 0, controls: OBJECT_INVALID, field_7c: 0 },
            luos: Vec::new(),
            puo_10: Slot::default(),
            object_4c: Slot::default(),
            sheet_50: Slot::default(),
            store_54: Slot::default(),
            object_58: Slot::default(),
        }
    }
}

/// What the client update did, counted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub updates: u64,
    /// What got to, by (the trailer's stage, its result).
    pub frames: BTreeMap<(u32, u32), u64>,
    /// 5/2 ObjControl frames sent, from and from UnloadModule.
    pub obj_control: u64,
    /// 3/8 DumpPlayer frames sent (one per module left).
    pub dumps: u64,
    /// ClearPlayerOnDestroyGame's runs, and the LUOs they destroyed.
    pub clears: u64,
    pub luos_destroyed: u64,
    /// The arrivals in a module (the state back to 2).
    pub arrivals: u64,
    /// The client's replies the server's pump handed on, by (first byte, major, minor).
    pub replies: BTreeMap<(u8, u8, u8), u64>,
    /// the game's steps the simulation does not model yet, by name, each time it passed one.
    pub not_modelled: BTreeMap<&'static str, u64>,
}

impl Tally {
    /// The tallies as one line.
    pub fn line(&self) -> String {
        let frames: Vec<String> = self.frames.iter().map(|((stage, result), n)| format!("stage {stage:#x} result {result} x{n}")).collect();
        let replies: Vec<String> = self.replies.iter().map(|((k, a, b), n)| format!("'{}' {a}/{b} x{n}", *k as char)).collect();
        let not: Vec<String> = self.not_modelled.iter().map(|(k, n)| format!("{k} x{n}")).collect();
        format!(
            "client update: tally: {} updates ({}), {} 5/2, {} 3/8, {} clears ({} LUOs destroyed), {} arrivals; replies: {}; not modelled: {}",
            self.updates,
            if frames.is_empty() { "none".into() } else { frames.join(", ") },
            self.obj_control,
            self.dumps,
            self.clears,
            self.luos_destroyed,
            self.arrivals,
            if replies.is_empty() { "none".into() } else { replies.join(", ") },
            if not.is_empty() { "none".into() } else { not.join(", ") }
        )
    }

    fn not_modelled(&mut self, what: &'static str) {
        *self.not_modelled.entry(what).or_default() += 1;
    }
}

/// Everything the server keeps for its client: held in `Server::client` while client updates are
/// on.
pub struct ClientState {
    pub player: SimPlayer,
    /// The loopback the frames go through (SendServerToPlayerMessage's frames into the client's
    /// ring; the client's replies into the server's).
    pub link: Link,
    /// Each creature's by id: the 'W' trailer's "this creature's player already got
    /// through every stage" flag (`tsl_net::stages::trailer`; set at
    /// reference logic), cleared where the creature is moved into an area and the 4/1 is sent
    /// (reference logic, reference logic). An id with no entry reads 0.
    pub flags_360: HashMap<u32, u32>,
    /// The lines the client update writes (one per decision that is not per-frame, the tallies
    /// and the check lines), until a caller takes them (`take_log`).
    pub log: Vec<String>,
    /// What was done, counted.
    pub tally: Tally,
    /// What the per-player GameObjUpdate keeps between frames (visit.rs: its tallies, the notes
    /// it writes once per module).
    pub visit: visit::VisitState,
    /// The high-resolution timer in microseconds (`timer_now`): the world timer's snapshot when
    /// client updates came on (`Runner::enable_client_updates`), then every frame's time, paused
    /// or not (`real_time_passes`).
    pub real_us: u64,
}

impl Default for ClientState {
    fn default() -> ClientState {
        ClientState::new()
    }
}

impl ClientState {
    /// Player 0 (`SimPlayer::new`), a new link (its checks from the environment), no set
    /// an empty log.
    pub fn new() -> ClientState {
        ClientState { player: SimPlayer::new(), link: Link::new(), flags_360: HashMap::new(), log: Vec::new(), tally: Tally::default(), visit: visit::VisitState::default(), real_us: 0 }
    }

    /// One line for the log (the oldest dropped past `KEEP`).
    pub fn note(&mut self, line: String) {
        if self.log.len() >= KEEP {
            self.log.remove(0);
        }
        self.log.push(line);
    }

    /// The link's own lines into the log, and the check's summary when 10 s have passed.
    fn take_link_notes(&mut self) {
        for n in self.link.take_notes() {
            self.note(n);
        }
        if let Some(line) = self.link.check_line_due() {
            self.note(line);
        }
    }

    fn send_obj_control(&mut self, object: u32, why: &str) -> bool {
        let sent = self.link.send(&tsl_net::small::object_control(object));
        self.tally.obj_control += 1;
        self.note(format!("client update: 5/2 ObjControl {object:#x} to player {} ({why}): {}", self.player.update.id, if sent { "sent" } else { "NOT sent" }));
        sent
    }
}

impl Runner {
    /// Turns the client updates on (as `enable_encounters` turns the encounters on): the server
    /// gets player 0 and the link to its client (`Server::client`), which the frame's
    /// UpdateClientGameObjects and ProcessReceivedFrames (app_frame.rs) use. Off, every caller of
    /// tsl-sim runs as before. A second call keeps the state the first made.
    pub fn enable_client_updates(&mut self) {
        if self.server.client.is_some() {
            return;
        }
        let mut c = ClientState::new();
        c.real_us = self.server.clock.snapshot;
        let p = c.player.update;
        c.note(format!(
            "client update: on: player {} in state {} from the start, controls {:#x}, the loopback's layers {} (server) and {} (client)",
            p.id, p.state, p.controls, c.link.server, c.link.client
        ));
        c.take_link_notes();
        self.server.client = Some(c);
    }

    /// The client's state, when client updates are on.
    pub fn client_state(&self) -> Option<&ClientState> {
        self.server.client.as_ref()
    }

    /// The client's state to change (a test's, or the viewer's pump of the client's side).
    pub fn client_state_mut(&mut self) -> Option<&mut ClientState> {
        self.server.client.as_mut()
    }
}

/// The lines written since the last call (none while client updates are off).
pub fn take_log(runner: &mut Runner) -> Vec<String> {
    runner.server.client.as_mut().map(|c| std::mem::take(&mut c.log)).unwrap_or_default()
}

/// calls over the runner (tsl-app's `ClientUpdate`). Handles are object ids (0:
/// none), as `SimFrame`'s are; the player's handle is its `UpdatePlayer::handle`, 0.
pub struct SimClientUpdate<'a> {
    pub runner: &'a mut Runner,
}

impl SimClientUpdate<'_> {
    fn client(&mut self) -> Option<&mut ClientState> {
        self.runner.server.client.as_mut()
    }
}

impl ClientUpdate for SimClientUpdate<'_> {
    /// CExoTimers::GetHighResolutionTimer: the world timer's snapshot in microseconds (from
    /// `TIMER_BASE`), so a headless run is repeatable ( section 3
    /// "Deviations").
    fn high_resolution_timer(&mut self) -> u64 {
        timer_now(&self.runner.server)
    }

    /// CSWSPlayer::GetGameObject: the creature the player controls (CSWParty::SetLeader
    /// calls SetGameObject ), `Party::controlled_creature`; 0 with none.
    fn player_object(&mut self, _player: Handle) -> Handle {
        let id = self.runner.server.party.controlled_creature();
        if id == OBJECT_INVALID { 0 } else { id }
    }

    /// The object's id (+4).
    fn object_id(&mut self, object: Handle) -> u32 {
        object
    }

    /// AsSWSCreature: the party's object is a creature (tsl-sim's party holds creature ids only).
    fn as_creature(&mut self, object: Handle) -> Handle {
        object
    }

    /// The creature's (the area it is entering): read only for a player in state 1 with
    /// 1, which the simulation's player never is until wave 4 models the in-transit phase.
    fn entering_area(&mut self, _creature: Handle) -> u32 {
        if let Some(c) = self.client() {
            c.tally.not_modelled("(the area being entered: wave 4)");
        }
        OBJECT_INVALID
    }

    /// CSWSObject::GetArea: the server's area when it holds the object, else 0.
    fn object_area(&mut self, object: Handle) -> Handle {
        let s = &self.runner.server;
        match s.area.as_ref() {
            Some(a) if object != 0 && a.objects.contains_key(&ObjectId(object)) => s.area_id(),
            _ => 0,
        }
    }

    fn send_object_update(&mut self, _player: Handle) {
        let frame = visit::update_player(self.runner);
        if let Some(c) = self.client() {
            c.tally.updates += 1;
            *c.tally.frames.entry((frame.stage, frame.result)).or_default() += 1;
        }
    }

    /// SendServerToPlayerGameObjUpdate_ObjControl(player id, object id).
    fn send_obj_control(&mut self, player: u32, object: u32) {
        let creature = self.runner.server.party.controlled_creature();
        let Some(c) = self.client() else { return };
        let was = c.player.update.controls;
        let why = if object == OBJECT_INVALID {
            format!(": player {player}'s creature {creature:#x} has no area, was {was:#x}")
        } else {
            format!(": player {player} controls a new object in an area, was {was:#x}")
        };
        c.send_obj_control(object, &why);
    }
}

pub fn update_client_game_objects(runner: &mut Runner, flag: u32) {
    let now = timer_now(&runner.server) - TIMER_BASE;
    let Some(c) = runner.server.client.as_mut() else { return };
    c.link.set_time(now);
    let mut players = [c.player.update];
    tsl_app::mainloop::update_client_game_objects(&mut SimClientUpdate { runner: &mut *runner }, &mut players, flag);
    if let Some(c) = runner.server.client.as_mut() {
        c.player.update = players[0];
        c.take_link_notes();
    }
}

/// CNetLayer::ProcessReceivedFrames(1) on the server's layer: the client's
/// replies handed to the server's owner (`ServerOwner`). Nothing without client updates on.
pub fn pump_server(runner: &mut Runner) {
    let now = timer_now(&runner.server) - TIMER_BASE;
    let Some(c) = runner.server.client.as_mut() else { return };
    c.link.set_time(now);
    let ClientState { link, tally, log, .. } = c;
    let mut owner = ServerOwner { tally, log };
    link.pump_server(&mut owner);
    c.take_link_notes();
}

/// The server's owner of its layer as far as this
/// wave goes: the client sends nothing until wave 4 (the 'p' 4/3 after a load) and wave 5 (the
/// 'p' 14/2 after a 5/2), so a reply is counted, its first of each kind logged, and not handled.
pub struct ServerOwner<'a> {
    pub tally: &'a mut Tally,
    pub log: &'a mut Vec<String>,
}

impl Owner for ServerOwner<'_> {
    /// PlayerListChange: never called without the handshake (wave 4).
    fn player_list_change(&mut self, _out: &mut dyn Outbound, player: PlayerId, joined: bool, _flags: u32) -> u32 {
        self.tally.not_modelled("PlayerListChange (the handshake: wave 4)");
        self.log.push(format!("client update: PlayerListChange(player {}, joined {joined}) not modelled until wave 4", player.0));
        0
    }

    /// HandleMessage with flag 0 returns 1; the reply itself is not handled yet.
    fn handle_message(&mut self, _out: &mut dyn Outbound, _player: PlayerId, frame: &[u8], _flags: u32) -> u32 {
        let key = (frame.first().copied().unwrap_or(0), frame.get(1).copied().unwrap_or(0), frame.get(2).copied().unwrap_or(0));
        let n = self.tally.replies.entry(key).or_default();
        *n += 1;
        if *n == 1 {
            self.log.push(format!(
                "client update: the server got '{}' {}/{} ({} bytes) from its client: not handled until waves 4 and 5 (the first of its kind; the tally counts the rest)",
                key.0 as char,
                key.1,
                key.2,
                frame.len()
            ));
        }
        1
    }
}

/// UnloadModule's per-player send at, after CObjectTableManager::RemovePlayer (not
/// modelled: the object table is the runtime): SendServerToPlayerModule_DumpPlayer, a
/// bare 3/8 (SendServerToPlayerMessage with no buffer allocates the 3 bytes).
pub fn dump_player(server: &mut Server) {
    let Some(c) = server.client.as_mut() else { return };
    c.tally.not_modelled("CObjectTableManager::RemovePlayer");
    let sent = c.link.send(&tsl_net::write::header_only(3, 8));
    c.tally.dumps += 1;
    let line = format!(
        "client update: UnloadModule: 3/8 DumpPlayer to player {}: {}",
        c.player.update.id,
        if sent { "sent" } else { "NOT sent" }
    );
    c.note(line);
    c.take_link_notes();
}

pub fn clear_player(server: &mut Server) {
    let Some(c) = server.client.as_mut() else { return };
    // `if (**(int **)(param_1 + 0x54) != 0)`: the store holds nothing until wave 5 sends the
    // inventory, so its first DWORD is 0 and ClearContainer does not run.
    c.tally.not_modelled("CSWSPlayerLUOInventory::ClearContainer");
    let p = &mut c.player;
    p.puo_10.renewed += 1;
    let luos = p.luos.len();
    p.luos.clear();
    p.sheet_50.renewed += 1;
    p.object_58.renewed += 1;
    p.object_4c.renewed += 1;
    p.store_54.renewed += 1;
    let (state, f7c, controls) = (p.update.state, p.update.field_7c, p.update.controls);
    p.update.state = 0;
    p.update.field_7c = 0;
    p.update.controls = OBJECT_INVALID;
    c.tally.clears += 1;
    c.tally.luos_destroyed += luos as u64;
    c.note(format!(
        "client update: UnloadModule: ClearPlayerOnDestroyGame: {luos} LUOs destroyed, and renewed; {state} -> 0, {f7c} -> 0, {controls:#x} -> 0x7f000000"
    ));
    c.send_obj_control(OBJECT_INVALID, "UnloadModule");
    c.take_link_notes();
}

/// UnloadModule's new object array (CGameObjectArray(1) with its counters from the start): every
/// creature of the module left was deleted with its area, and its with it, so the ids the
/// next module hands out again start with the flag 0.
pub fn objects_renewed(server: &mut Server) {
    let Some(c) = server.client.as_mut() else { return };
    let n = c.flags_360.len();
    c.flags_360.clear();
    c.note(format!("client update: UnloadModule: the object array renewed: {n} creatures' gone with them"));
}

/// The party arrives in the next module (the simulation's MovePlayerToArea and PositionParty
/// `Server::enter_module_from`): the creature moved into the area has its cleared, as the
/// game's move does with the 4/1 (reference logic), and the player is back in state 2. In the
/// exe the player reaches 2 only at the client's 'p' 4/3 after the 4/1 (wave 4); until then the
/// simulation sends no 4/1 and takes the arrival as that reply.
pub fn arrive(server: &mut Server) {
    let pc = server.party.controlled_creature();
    let Some(c) = server.client.as_mut() else { return };
    c.flags_360.remove(&pc);
    let was = c.player.update.state;
    c.player.update.state = 2;
    c.tally.arrivals += 1;
    c.tally.not_modelled("4/1 ClientArea and the client's 'p' 4/3 (wave 4): the arrival sets state 2");
    c.note(format!(
        "client update: arrival in {}: player {} state {was} -> 2 (wave 4's 4/3 replaced), creature {pc:#x}'s cleared (global_0056.c:787)",
        server.module.name, c.player.update.id
    ));
}
