//! # The object (size 0x2007c)
//!
//! # Frames in the ring
//!
//! `u32` length, the bytes, then 1 to 4 pad bytes to a multiple of 4 (a length that is already a
//! multiple of 4 still gets 4). The write offset wraps to 0 when it is above 0xffff *at the start
//! of the next send* (a frame may run past 0x10000 into the spill). The reader wraps the same way.
//! The overflow test (the frame would end beyond read + 0x10000) only formats a message: the
//! exe goes on and overwrites unread frames.
//!
//! # Modes
//!
//! [`Mode::ExeCompatible`] keeps the game's quirks:
//! the overflow does not stop the write; a BNCS whose password check fails still marks the player
//! connected and stores its name; a kind other than 0x20 and 0x40 sets both the player and admin
//! flags; a name over 255 bytes is sent with a length byte that wraps; `SendMessageToPlayer`
//! ignores the player id. [`Mode::Clean`] (Rust to Rust) refuses what the engine lets through:
//! an overflowing send, a rejected player changing the table, an over-long name. The ring and
//! handshake bytes are the same in both modes.
//!
//! One deliberate difference in both modes: a frame that would end beyond the 128 KB buffer
//! is refused and counted in
//! [`Net::faults`]; the same for a ring whose frame length reaches beyond the buffer.

use crate::owner::{Outbound, Owner};
use crate::transport::SendError;
use tsl_net::ids::PlayerId;

/// Offsets where the nominal ring wraps (64 KB).
pub const RING_SPAN: u32 = 0x10000;
/// The bytes of buffer in front of the layer's fields (ring plus spill).
pub const BUFFER_SIZE: usize = 0x20000;
/// `sizeof(CNetLayer)`.
pub const OBJECT_SIZE: usize = 0x2007c;
/// The fields after the buffer, in bytes (OBJECT_SIZE - BUFFER_SIZE).
pub const FIELDS_SIZE: usize = OBJECT_SIZE - BUFFER_SIZE;

/// Field offsets from the start of the object.
pub mod offset {
    pub const READ: usize = 0x20000;
    pub const WRITE: usize = 0x20004;
    pub const OWNER: usize = 0x20008;
    pub const PEER: usize = 0x2000c;
    pub const INITIALISED: usize = 0x20010;
    pub const PLAYER_INFO: usize = 0x20014;
    pub const SERVER_MODE: usize = 0x2003c;
    pub const SERVER_NAME: usize = 0x20040;
    pub const PASSWORD_PLAYER: usize = 0x20048;
    pub const PASSWORD_GAME_MASTER: usize = 0x20050;
    pub const PASSWORD_ADMIN: usize = 0x20058;
    pub const CONNECTING: usize = 0x20060;
    pub const PASSWORD: usize = 0x20064;
    pub const KIND: usize = 0x2006c;
    pub const BNCR_STATE: usize = 0x20070;
    pub const BNCR_ACCEPTED: usize = 0x20074;
    pub const BNCR_RESULT: usize = 0x20078;
}

/// Connection kinds (the BNCS kind byte).
pub const KIND_PLAYER: u32 = 0x10;
pub const KIND_GAME_MASTER: u32 = 0x20;
pub const KIND_ADMIN: u32 = 0x40;

/// `UpdateStatusLoop`'s message value that polls the connection.
pub const STATUS_POLL: u32 = 0x40_0000;

/// A layer's index in its [`Net`].
pub type LayerId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    ExeCompatible,
    Clean,
}

/// What a layer's owner can do while the layer calls
/// it: the [`Outbound`] the model builds for an owner call. It sends through the layer itself
/// and answers `GetPlayerInfo`. A layer has no connections to end: `close` does nothing.
pub struct LayerOutbound<'a> {
    net: &'a mut Net,
    layer: LayerId,
}

impl<'a> LayerOutbound<'a> {
    pub fn new(net: &'a mut Net, layer: LayerId) -> Self {
        LayerOutbound { net, layer }
    }
}

impl Outbound for LayerOutbound<'_> {
    fn send(&mut self, to: PlayerId, frame: Vec<u8>) -> Result<(), SendError> {
        if self.net.send_message_to_player(self.layer, to, &frame) {
            Ok(())
        } else if self.net.layers[self.layer].peer.is_none() {
            Err(SendError::NoSuchPlayer)
        } else {
            // The peer's ring would overflow (clean mode) or the frame passes the buffer.
            Err(SendError::Full)
        }
    }

    fn close(&mut self, _player: PlayerId) {}

    fn player_info(&self, _player: PlayerId) -> Option<PlayerInfo> {
        Some(self.net.layers[self.layer].player_info.clone())
    }
}

/// The text before a C string's first NUL.
fn cstr(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().copied().take_while(|&b| b != 0).collect()
}

/// `CExoString::operator==(const char*)` against "": true for a null or empty string.
fn is_empty(s: &[u8]) -> bool {
    s.is_empty()
}

/// C-locale `isgraph`.
fn is_graph(b: u8) -> bool {
    (0x21..=0x7e).contains(&b)
}

/// The text `SendMessageToPlayer` formats when a frame would overflow the ring (it goes nowhere:
/// the engine builds it in a local CExoString and destroys it). `data` is the frame, `len` its
/// length; the first 8 bytes show as a character (`_` when not printable or missing) and hex.
pub fn overflow_message(len: u32, data: &[u8]) -> String {
    let mut parts = Vec::with_capacity(8);
    for i in 0..8usize {
        let (c, v) = match data.get(i) {
            Some(&b) if (i as u32) < len => (if is_graph(b) { b as char } else { '_' }, b),
            _ => ('_', 0),
        };
        parts.push(format!("{c} {v:x}"));
    }
    format!(
        "CNetLayer::SendMessageToPlayer - Message Buffer Overflow! Message Header Follows:\nSize = {}! <{}>\n",
        len as i32,
        parts.join(", ")
    )
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerInfo {
    pub connected: u32,
    pub name: Vec<u8>,
    /// : the player flag (a CSWSPlayer is made for it).
    pub player: u32,
    pub game_master: u32,
    /// : the admin flag (a CSWSSysAdmin is made for it).
    pub admin: u32,
}

impl PlayerInfo {
    pub fn reset(&mut self) {
        self.connected = 0;
        self.name.clear();
        self.player = 0;
        self.game_master = 0;
        self.admin = 0;
    }
}

/// One layer's state: the object, field by field.
#[derive(Clone)]
pub struct NetLayer {
    ring: Box<[u8]>,
    in_flight_next: u32,
    pub read: u32,
    pub write: u32,
    /// : the owner's address in the engine; an opaque token here.
    pub owner: u32,
    pub peer: Option<LayerId>,
    pub initialised: u32,
    pub player_info: PlayerInfo,
    pub server_mode: u32,
    pub server_name: Vec<u8>,
    pub password_player: Vec<u8>,
    pub password_game_master: Vec<u8>,
    pub password_admin: Vec<u8>,
    pub connecting: u32,
    pub password: Vec<u8>,
    pub kind: u32,
    pub bncr_state: u32,
    pub bncr_accepted: u32,
    pub bncr_result: u32,
}

impl Default for NetLayer {
    /// A zeroed object.
    fn default() -> Self {
        NetLayer {
            ring: vec![0u8; BUFFER_SIZE].into_boxed_slice(),
            in_flight_next: 0,
            read: 0,
            write: 0,
            owner: 0,
            peer: None,
            initialised: 0,
            player_info: PlayerInfo::default(),
            server_mode: 0,
            server_name: Vec::new(),
            password_player: Vec::new(),
            password_game_master: Vec::new(),
            password_admin: Vec::new(),
            connecting: 0,
            password: Vec::new(),
            kind: 0,
            bncr_state: 0,
            bncr_accepted: 0,
            bncr_result: 0,
        }
    }
}

impl NetLayer {
    /// The inbound buffer (0x20000 bytes).
    pub fn ring(&self) -> &[u8] {
        &self.ring
    }

    pub fn ring_mut(&mut self) -> &mut [u8] {
        &mut self.ring
    }

    /// : the peer pointer.
    pub fn set_peer(&mut self, peer: Option<LayerId>) {
        self.peer = peer;
    }

    /// : the layer's one PlayerInfo; the player id argument is ignored.
    pub fn get_player_info(&self, _player: PlayerId) -> &PlayerInfo {
        &self.player_info
    }

    /// StartServerMode(name): false when already on; the three passwords are cleared.
    pub fn start_server_mode(&mut self, name: &[u8]) -> bool {
        if self.server_mode == 1 {
            return false;
        }
        self.server_mode = 1;
        self.server_name = cstr(name);
        self.password_player.clear();
        self.password_game_master.clear();
        self.password_admin.clear();
        true
    }

    /// EndServerMode.
    pub fn end_server_mode(&mut self) -> bool {
        if self.server_mode == 0 {
            return false;
        }
        self.server_mode = 0;
        true
    }

    /// : stops connecting and clears the BNCR state. False when not connecting.
    pub fn cancel_connect(&mut self) -> bool {
        if self.connecting == 0 {
            return false;
        }
        self.connecting = 0;
        self.bncr_state = 0;
        self.bncr_accepted = 0;
        self.bncr_result = 0;
        true
    }

    /// : 0 when not connecting, the accepted flag once a reply is in, else 2 (pending).
    pub fn connection_status(&self) -> u32 {
        if self.connecting == 0 {
            0
        } else if self.bncr_state == 1 {
            self.bncr_accepted
        } else {
            2
        }
    }

    /// UpdateStatusLoop(message): on [`STATUS_POLL`] while connecting, a finished
    /// connection (accepted or not, anything but "pending") ends the connecting state. Always true.
    pub fn update_status_loop(&mut self, message: u32) -> bool {
        if message == STATUS_POLL && self.connecting == 1 && self.connection_status() != 2 {
            self.cancel_connect();
        }
        true
    }

    /// HandleBNCRMessage(player, frame, len): the reply to our BNCS. False unless the
    /// frame is 10 bytes; a reply that is not 'A' only sets the result to 0; "AC" (accepted)
    /// sets the reply, accepted and result flags to 1.
    pub fn handle_bncr_message(&mut self, _player: PlayerId, frame: &[u8]) -> bool {
        if frame.len() != 10 {
            return false;
        }
        if frame[4] != b'A' {
            self.bncr_result = 0;
            return true;
        }
        if frame[5] == b'C' {
            self.bncr_state = 1;
            self.bncr_accepted = 1;
            self.bncr_result = 1;
        }
        true
    }

    /// The fields after the buffer as the engine lays them out (OBJECT_SIZE - BUFFER_SIZE bytes).
    /// Strings are CExoStrings in the engine (a pointer and a capacity): their 8 bytes are zero here
    /// and compared by content through [`NetLayer::strings`]. `address_of` gives a layer's
    /// address for the peer field.
    pub fn fields_image(&self, address_of: &dyn Fn(LayerId) -> u32) -> [u8; FIELDS_SIZE] {
        let mut out = [0u8; FIELDS_SIZE];
        let mut put = |at: usize, v: u32| {
            let i = at - BUFFER_SIZE;
            out[i..i + 4].copy_from_slice(&v.to_le_bytes());
        };
        put(offset::READ, self.read);
        put(offset::WRITE, self.write);
        put(offset::OWNER, self.owner);
        put(offset::PEER, self.peer.map_or(0, address_of));
        put(offset::INITIALISED, self.initialised);
        put(offset::PLAYER_INFO, self.player_info.connected);
        put(offset::PLAYER_INFO + 0x1c, self.player_info.player);
        put(offset::PLAYER_INFO + 0x20, self.player_info.game_master);
        put(offset::PLAYER_INFO + 0x24, self.player_info.admin);
        put(offset::SERVER_MODE, self.server_mode);
        put(offset::CONNECTING, self.connecting);
        put(offset::KIND, self.kind);
        put(offset::BNCR_STATE, self.bncr_state);
        put(offset::BNCR_ACCEPTED, self.bncr_accepted);
        put(offset::BNCR_RESULT, self.bncr_result);
        out
    }

    /// The CExoString fields: (offset, text).
    pub fn strings(&self) -> [(usize, &[u8]); 6] {
        [
            (offset::PLAYER_INFO + 4, &self.player_info.name),
            (offset::SERVER_NAME, &self.server_name),
            (offset::PASSWORD_PLAYER, &self.password_player),
            (offset::PASSWORD_GAME_MASTER, &self.password_game_master),
            (offset::PASSWORD_ADMIN, &self.password_admin),
            (offset::PASSWORD, &self.password),
        ]
    }

    fn clear_strings(&mut self) {
        self.player_info.name.clear();
        self.server_name.clear();
        self.password_player.clear();
        self.password_game_master.clear();
        self.password_admin.clear();
        self.password.clear();
    }
}

/// A frame a layer sent (recorded while [`Net::trace`] is on).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub from: LayerId,
    pub to: LayerId,
    pub frame: Vec<u8>,
}

/// The layers of one process and the registry global that links them.
#[derive(Default)]
pub struct Net {
    pub mode: Mode,
    pub layers: Vec<NetLayer>,
    /// : the first initialised layer, until it shuts down.
    pub registered: Option<LayerId>,
    /// Overflow messages formatted so far, and the last one.
    pub overflows: u64,
    pub last_overflow: Option<String>,
    /// Frames that would run beyond the buffer, or lengths in a ring that do (refused here; the
    /// exe corrupts memory).
    pub faults: u64,
    /// Record every successful send in `sent`.
    pub trace: bool,
    pub sent: Vec<Sent>,
}

impl Net {
    pub fn new(mode: Mode) -> Net {
        Net { mode, ..Net::default() }
    }

    /// Adds a zeroed layer and constructs it.
    pub fn add_layer(&mut self) -> LayerId {
        self.layers.push(NetLayer::default());
        let id = self.layers.len() - 1;
        self.construct(id);
        id
    }

    /// CNetLayer::CNetLayer: the player record reset, the strings empty, no peer, not
    /// initialised. The buffer, offsets, owner and the rest are left as they were.
    pub fn construct(&mut self, id: LayerId) {
        let l = &mut self.layers[id];
        l.player_info.reset();
        l.server_name.clear();
        l.password_player.clear();
        l.password_game_master.clear();
        l.password_admin.clear();
        l.password.clear();
        l.peer = None;
        l.initialised = 0;
    }

    /// CNetLayer::~CNetLayer: shuts down if initialised (== 1), then frees the strings.
    pub fn destruct(&mut self, id: LayerId) {
        if self.layers[id].initialised == 1 {
            self.shut_down(id);
        }
        self.layers[id].clear_strings();
    }

    /// the start-up the app calls with itself as `owner`: links this layer with the
    /// registered one (the first becomes the registered layer), resets the offsets, and (if not
    /// already initialised) takes the owner and resets the state. The links and offsets are reset
    /// even when it returns false.
    pub fn initialize(&mut self, id: LayerId, owner: u32) -> bool {
        match self.registered {
            None => self.registered = Some(id),
            Some(other) => {
                self.layers[id].set_peer(Some(other));
                self.layers[other].set_peer(Some(id));
            }
        }
        let l = &mut self.layers[id];
        l.read = 0;
        l.write = 0;
        if l.initialised == 1 {
            return false;
        }
        l.owner = owner;
        l.initialised = 1;
        l.server_mode = 0;
        l.player_info.reset();
        l.connecting = 0;
        l.kind = 0;
        l.bncr_state = 0;
        l.bncr_accepted = 0;
        l.bncr_result = 0;
        true
    }

    /// ShutDown: ends server mode, unlinks the peer (but keeps its own peer pointer), and
    /// gives the registry to its peer if it held it. False when not initialised.
    pub fn shut_down(&mut self, id: LayerId) -> bool {
        if self.layers[id].initialised == 0 {
            return false;
        }
        if self.layers[id].server_mode == 1 {
            self.layers[id].end_server_mode();
        }
        if let Some(p) = self.layers[id].peer {
            self.layers[p].set_peer(None);
        }
        if self.registered == Some(id) {
            self.registered = self.layers[id].peer;
        }
        self.layers[id].initialised = 0;
        true
    }

    /// SendMessageToPlayer: writes `data` into the **peer's** ring. The player id and
    /// the fourth argument are ignored. False without a peer (and, in Clean mode, on overflow
    /// in both modes when the frame would pass the end of the buffer).
    pub fn send_message_to_player(&mut self, id: LayerId, _player: PlayerId, data: &[u8]) -> bool {
        let Some(p) = self.layers[id].peer else { return false };
        let len = data.len() as u32;
        let (peer_write, peer_read, in_flight_next) = (self.layers[p].write, self.layers[p].read, self.layers[p].in_flight_next);
        let plan = crate::predict::plan_send(peer_write, peer_read, len);
        let (w, end) = (plan.start, plan.end);
        let unread_start = peer_read.max(in_flight_next);
        let wrap_overwrite = (peer_write >= RING_SPAN && unread_start < RING_SPAN && end > unread_start)
            || (peer_write < unread_start && end > unread_start);
        if plan.overflow || (self.mode == Mode::Clean && wrap_overwrite) {
            self.overflows += 1;
            self.last_overflow = Some(overflow_message(len, data));
            if self.mode == Mode::Clean {
                return false;
            }
        }
        let body = w as usize + 4;
        if plan.fault {
            self.faults += 1;
            return false;
        }
        let ring = &mut self.layers[p].ring;
        ring[w as usize..body].copy_from_slice(&len.to_le_bytes());
        ring[body..body + data.len()].copy_from_slice(data);
        self.layers[p].write = end;
        if self.trace {
            self.sent.push(Sent { from: id, to: p, frame: data.to_vec() });
        }
        true
    }

    /// ProcessReceivedFrames(enable): hands every frame in the layer's ring to
    /// `NonWindowMessages` (frames starting "BN") or to the owner's `handle_message` (flag 0).
    /// Does nothing when `enable` is 0.
    pub fn process_received_frames(&mut self, id: LayerId, owner: &mut dyn Owner, enable: u32) {
        const MAX_DRAIN_FRAMES: usize = 65_536;
        for _ in 0..MAX_DRAIN_FRAMES {
            if enable == 0 {
                return;
            }
            let l = &mut self.layers[id];
            if l.read == l.write {
                return;
            }
            if l.read >= RING_SPAN {
                l.read = 0;
            }
            let at = l.read as usize;
            if at + 4 > BUFFER_SIZE {
                self.faults += 1;
                l.read = l.write;
                return;
            }
            let len = u32::from_le_bytes(l.ring[at..at + 4].try_into().unwrap());
            let body = at + 4;
            let pad = 4 - len % 4;
            let end = body as u64 + len as u64 + pad as u64;
            if end > BUFFER_SIZE as u64 {
                self.faults += 1;
                l.read = l.write;
                return;
            }
            // the engine stores read + 4 before dispatching and read = next after.
            l.read = body as u32;
            let next = end as u32;
            l.in_flight_next = next;
            // The frame and its pad (`NonWindowMessages` looks at bytes 0..4 even of a short frame).
            let context = l.ring[body..end as usize].to_vec();
            if context[0] == b'B' && context[1] == b'N' {
                self.non_window_messages_in(id, owner, PlayerId::HOST, &context, len as usize, Some(body));
            } else {
                owner.handle_message(&mut LayerOutbound::new(self, id), PlayerId::HOST, &context[..len as usize], 0);
            }
            self.layers[id].read = next;
            self.layers[id].in_flight_next = 0;
        }
        // Defensive breaker if ring offsets were desynced across wraps.
        self.faults += 1;
        let w = self.layers[id].write;
        self.layers[id].read = w;
    }

    /// NonWindowMessages(player, frame): "BN" frames are consumed here (BNCS in server
    /// mode, BNCR while connecting, any other silently); everything else goes to the owner with
    /// flag 1. Always returns 0. Bytes past `frame` read as 0.
    pub fn non_window_messages(&mut self, id: LayerId, owner: &mut dyn Owner, player: PlayerId, frame: &[u8]) -> u32 {
        let mut context = frame.to_vec();
        context.extend_from_slice(&[0; 8]);
        self.non_window_messages_in(id, owner, player, &context, frame.len(), None)
    }

    /// `context` holds the frame and at least 4 bytes (what follows the frame in memory). `live` is
    /// the offset of the frame in layer `id`'s own ring when ProcessReceivedFrames passes it on: the
    /// exe hands NonWindowMessages a pointer *into the ring*, not a copy, so whatever the BNCS
    /// handler writes there (the reply goes to the peer's ring, and a layer that is its own peer
    /// writes it over the frame it is handling) is what the BNCR test and HandleBNCRMessage read
    /// next (net-reference seed 987654321, case 4161: the reply "BNCRAC" read back as the layer's own
    /// BNCR).
    fn non_window_messages_in(&mut self, id: LayerId, owner: &mut dyn Owner, player: PlayerId, context: &[u8], len: usize, live: Option<usize>) -> u32 {
        let mut context = std::borrow::Cow::Borrowed(context);
        let mut handled = false;
        if context.first() == Some(&b'B') && context.get(1) == Some(&b'N') {
            let b = |c: &[u8], i: usize| c.get(i).copied().unwrap_or(0);
            if self.layers[id].server_mode == 1 && b(&context, 2) == b'C' && b(&context, 3) == b'S' && len >= 7 {
                let frame = context[..len.min(context.len())].to_vec();
                self.handle_bncs_message(id, owner, player, &frame);
                if let Some(body) = live {
                    // Read the frame again, from the ring as the handler left it.
                    let end = (body + context.len()).min(BUFFER_SIZE);
                    context = std::borrow::Cow::Owned(self.layers[id].ring[body..end].to_vec());
                }
            }
            if self.layers[id].connecting == 1 && b(&context, 2) == b'C' && b(&context, 3) == b'R' {
                let frame = context[..len.min(context.len())].to_vec();
                self.layers[id].handle_bncr_message(player, &frame);
            }
            handled = true;
        }
        let frame = &context[..len.min(context.len())];
        if !handled {
            owner.handle_message(&mut LayerOutbound::new(self, id), player, frame, 1);
        }
        0
    }

    /// HandleBNCSMessage(player, frame): a client's connect request: the kind at byte 7
    /// the name length at byte 8, the name from byte 9. Frames shorter than 9 bytes, or whose
    /// length is not name length + 9, are dropped without an answer. Otherwise the player record
    /// takes the name and the flags for the kind, and a 10-byte BNCR goes back
    /// ("BNCR", 'A', 'C' if the kind's password is empty (and then the owner's PlayerListChange
    /// (0, 1, 0) runs) else 'P', the kind, 'U', 0, 0). Always true.
    pub fn handle_bncs_message(&mut self, id: LayerId, owner: &mut dyn Owner, _player: PlayerId, frame: &[u8]) -> bool {
        if frame.len() < 9 {
            return true;
        }
        let kind = frame[7] as u32;
        let name_len = frame[8] as usize;
        if frame.len() != name_len + 9 {
            return true;
        }
        let name = cstr(&frame[9..9 + name_len]);
        let accepted = {
            let l = &self.layers[id];
            match kind {
                KIND_PLAYER => is_empty(&l.password_player),
                KIND_GAME_MASTER => is_empty(&l.password_game_master),
                KIND_ADMIN => is_empty(&l.password_admin),
                _ => false,
            }
        };
        let touch = accepted || self.mode == Mode::ExeCompatible;
        if touch {
            let l = &mut self.layers[id];
            l.player_info.name = name;
            l.player_info.connected = 1;
            // The flags are set from the password of the kind (a kind other than 0x20 and 0x40
            // is treated as a player, and checks the player password).
            let (check, admin, game_master, player) = match kind {
                KIND_ADMIN => (is_empty(&l.password_admin), 1, 0, 0),
                KIND_GAME_MASTER => (is_empty(&l.password_game_master), 0, 1, 0),
                _ => (is_empty(&l.password_player), 1, 0, 1),
            };
            if check {
                l.player_info.admin = admin;
                l.player_info.game_master = game_master;
                l.player_info.player = player;
            }
        }
        let reply = [b'B', b'N', b'C', b'R', b'A', if accepted { b'C' } else { b'P' }, kind as u8, b'U', 0, 0];
        if accepted {
            owner.player_list_change(&mut LayerOutbound::new(self, id), PlayerId::HOST, true, 0);
        }
        self.send_message_to_player(id, PlayerId::HOST, &reply);
        true
    }

    /// the client's connect: sends "BNCS" ('B','N','C','S','U',0,0, kind, name
    /// length, the name) to the peer and starts waiting for the BNCR. False while already
    /// connecting. A name over 255 bytes goes out with a wrapped length byte in Exe mode and is
    /// refused in Clean mode. `kind` is stored whole; its low byte goes on the wire.
    pub fn connect(&mut self, id: LayerId, name: &[u8], password: &[u8], kind: u32) -> bool {
        if self.layers[id].connecting == 1 {
            return false;
        }
        let name = cstr(name);
        if self.mode == Mode::Clean && name.len() > 255 {
            return false;
        }
        self.layers[id].connecting = 0;
        let mut frame = vec![b'B', b'N', b'C', b'S', b'U', 0, 0, kind as u8, name.len() as u8];
        frame.extend_from_slice(&name);
        self.send_message_to_player(id, PlayerId::HOST, &frame);
        let l = &mut self.layers[id];
        l.connecting = 1;
        l.password = cstr(password);
        l.kind = kind;
        l.bncr_state = 0;
        l.bncr_accepted = 0;
        l.bncr_result = 0;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An owner that records what it is called with.
    #[derive(Default)]
    struct Recorder {
        changes: Vec<(PlayerId, u32, u32)>,
        messages: Vec<(PlayerId, Vec<u8>, u32)>,
    }

    impl Owner for Recorder {
        fn player_list_change(&mut self, _: &mut dyn Outbound, player: PlayerId, joined: bool, flags: u32) -> u32 {
            self.changes.push((player, joined as u32, flags));
            0
        }
        fn handle_message(&mut self, _: &mut dyn Outbound, player: PlayerId, frame: &[u8], flags: u32) -> u32 {
            self.messages.push((player, frame.to_vec(), flags));
            0
        }
    }

    fn pair(mode: Mode) -> (Net, LayerId, LayerId) {
        let mut net = Net::new(mode);
        net.trace = true;
        let a = net.add_layer();
        let b = net.add_layer();
        assert!(net.initialize(a, 0xaaa0));
        assert!(net.initialize(b, 0xbbb0));
        (net, a, b)
    }

    #[test]
    fn the_object_layout() {
        assert_eq!(OBJECT_SIZE, 0x2007c);
        assert_eq!(FIELDS_SIZE, 0x7c);
        assert_eq!(offset::PLAYER_INFO + 0x28, offset::SERVER_MODE);
        assert_eq!(offset::PASSWORD + 8, offset::KIND);
        assert_eq!(offset::BNCR_RESULT + 4, OBJECT_SIZE);
        let l = NetLayer::default();
        assert_eq!(l.fields_image(&|_| 0), [0u8; FIELDS_SIZE]);
    }

    #[test]
    fn initialize_links_the_second_layer_to_the_first() {
        let mut net = Net::new(Mode::ExeCompatible);
        let (a, b) = (net.add_layer(), net.add_layer());
        assert!(net.initialize(a, 1));
        assert_eq!(net.registered, Some(a));
        assert_eq!(net.layers[a].peer, None);
        assert!(net.initialize(b, 2));
        assert_eq!((net.layers[a].peer, net.layers[b].peer), (Some(b), Some(a)));
        // A second initialise resets the offsets and relinks but does not take the owner again.
        net.layers[b].read = 8;
        net.layers[b].write = 8;
        assert!(!net.initialize(b, 3));
        assert_eq!((net.layers[b].read, net.layers[b].write, net.layers[b].owner), (0, 0, 2));
    }

    /// net-reference `--seed 987654321`, case 4161. the engine gives NonWindowMessages a pointer into the
    /// ring, not a copy: a layer that is its own peer, in server mode and connecting, answers a BNCS
    /// by writing the BNCR reply over the very frame it is handling (the write offset was past the
    /// ring's span, so the reply starts at 0), and the BNCR test that follows the BNCS test reads
    /// the reply: the layer accepts its own reply in the same call. The model once copied the frame
    /// first and never saw it.
    #[test]
    fn a_bncs_reply_written_over_the_frame_is_read_as_the_bncr_that_follows() {
        for mode in [Mode::ExeCompatible, Mode::Clean] {
            let mut net = Net::new(mode);
            let a = net.add_layer();
            net.initialize(a, 1);
            net.initialize(a, 1);
            assert_eq!(net.layers[a].peer, Some(a));
            assert!(net.layers[a].start_server_mode(b"srv"));
            assert!(net.connect(a, b"l", b"", 0x20), "writes the BNCS (10 bytes, 16 with its header) at 0");
            // A frame that ends the ring's span exactly: the next send starts at 0 again.
            assert!(net.send_message_to_player(a, PlayerId::HOST, &vec![b'P'; 65512]));
            assert_eq!((net.layers[a].read, net.layers[a].write), (0, 65536));
            let mut owner = Recorder::default();
            net.process_received_frames(a, &mut owner, 1);
            let l = &net.layers[a];
            assert_eq!(&l.ring()[4..14], b"BNCRAC U\x00\x00", "the reply sits where the request was");
            // The BNCS was answered (accepted: the player list change ran) and its reply read as the
            // BNCR a connecting layer waits for, in the same dispatch.
            assert_eq!(owner.changes.len(), 1);
            assert_eq!((l.bncr_state, l.bncr_accepted, l.bncr_result), (1, 1, 1));
            assert_eq!((l.read, l.write), (16, 16), "the loop stops: read caught up with the wrapped write");
        }
    }

    #[test]
    fn the_first_layer_initialised_twice_is_its_own_peer() {
        let mut net = Net::new(Mode::ExeCompatible);
        let a = net.add_layer();
        net.initialize(a, 1);
        net.initialize(a, 1);
        assert_eq!(net.layers[a].peer, Some(a));
    }

    #[test]
    fn shut_down_unlinks_the_peer_and_passes_on_the_registry() {
        let (mut net, a, b) = pair(Mode::ExeCompatible);
        assert_eq!(net.registered, Some(a));
        net.layers[a].start_server_mode(b"srv");
        assert!(net.shut_down(a));
        assert_eq!(net.layers[a].server_mode, 0);
        assert_eq!(net.layers[b].peer, None);
        assert_eq!(net.layers[a].peer, Some(b), "the layer keeps its own peer pointer");
        assert_eq!(net.registered, Some(b));
        assert!(!net.shut_down(a));
    }

    #[test]
    fn shutting_down_a_self_linked_layer_clears_the_registry() {
        let mut net = Net::new(Mode::ExeCompatible);
        let a = net.add_layer();
        net.initialize(a, 1);
        net.initialize(a, 1);
        assert!(net.shut_down(a));
        assert_eq!(net.registered, None);
    }

    #[test]
    fn destruct_shuts_down_only_when_initialised_is_one_and_empties_the_strings() {
        let (mut net, a, b) = pair(Mode::ExeCompatible);
        net.layers[a].player_info.name = b"x".to_vec();
        net.layers[a].server_name = b"y".to_vec();
        net.destruct(a);
        assert_eq!(net.layers[a].initialised, 0);
        assert_eq!(net.layers[b].peer, None);
        assert!(net.layers[a].player_info.name.is_empty() && net.layers[a].server_name.is_empty());
        net.layers[b].initialised = 5;
        net.destruct(b);
        assert_eq!(net.layers[b].initialised, 5, "not shut down unless it is exactly 1");
    }

    #[test]
    fn a_frame_is_a_length_the_bytes_and_one_to_four_pad_bytes() {
        let (mut net, a, b) = pair(Mode::ExeCompatible);
        for (len, advance) in [(0usize, 8u32), (1, 8), (3, 8), (4, 12), (5, 12), (8, 16)] {
            let before = net.layers[b].write;
            assert!(net.send_message_to_player(a, PlayerId::HOST, &vec![7; len]));
            assert_eq!(net.layers[b].write - before, advance, "len {len}");
        }
    }

    #[test]
    fn frames_come_out_in_order_and_the_ring_wraps() {
        let (mut net, a, b) = pair(Mode::ExeCompatible);
        let mut owner = Recorder::default();
        let mut expected = Vec::new();
        for i in 0..40u32 {
            let frame: Vec<u8> = std::iter::repeat_n(b'P', 3).chain((0..(i * 509 % 4000)).map(|k| (k + i) as u8)).collect();
            assert!(net.send_message_to_player(a, PlayerId::HOST, &frame), "frame {i}");
            expected.push((PlayerId::HOST, frame, 0));
            if i % 3 == 2 {
                net.process_received_frames(b, &mut owner, 1);
            }
        }
        net.process_received_frames(b, &mut owner, 1);
        assert_eq!(owner.messages, expected);
        assert_eq!(net.overflows, 0);
        assert_eq!(net.layers[b].read, net.layers[b].write);
        assert!(net.layers[b].write > RING_SPAN || net.layers[b].write < 0x8000, "the ring wrapped");
    }

    #[test]
    fn the_write_offset_above_0xffff_wraps_to_zero_on_the_next_send() {
        let (mut net, a, b) = pair(Mode::ExeCompatible);
        let mut owner = Recorder::default();
        net.layers[b].read = 0xfff0;
        net.layers[b].write = 0xfff0;
        assert!(net.send_message_to_player(a, PlayerId::HOST, &[b'P'; 20]));
        assert_eq!(net.layers[b].write, 0xfff0 + 4 + 20 + 4, "past 0xffff: the frame runs into the spill");
        net.process_received_frames(b, &mut owner, 1);
        assert_eq!(owner.messages.len(), 1);
        assert_eq!(net.layers[b].read, net.layers[b].write);
        // Both offsets are 0x1000c now (above 0xffff): the next send starts at 0, and the reader wraps too.
        assert!(net.send_message_to_player(a, PlayerId::HOST, b"Pxyz"));
        assert_eq!(&net.layers[b].ring()[..8], &[4, 0, 0, 0, b'P', b'x', b'y', b'z']);
        net.process_received_frames(b, &mut owner, 1);
        assert_eq!(owner.messages[1].1, b"Pxyz");
    }

    #[test]
    fn process_does_nothing_when_disabled_and_a_send_needs_a_peer() {
        let (mut net, a, b) = pair(Mode::ExeCompatible);
        let mut owner = Recorder::default();
        net.send_message_to_player(a, PlayerId::HOST, b"Pq");
        net.process_received_frames(b, &mut owner, 0);
        assert!(owner.messages.is_empty());
        net.layers[a].peer = None;
        assert!(!net.send_message_to_player(a, PlayerId::HOST, b"Pq"));
    }

    #[test]
    fn the_player_id_is_ignored() {
        let (mut net, a, b) = pair(Mode::ExeCompatible);
        let mut owner = Recorder::default();
        net.send_message_to_player(a, PlayerId::ALL_CLIENTS, b"Pa");
        net.send_message_to_player(a, PlayerId(12345), b"Pb");
        net.process_received_frames(b, &mut owner, 1);
        assert_eq!(owner.messages, vec![(PlayerId::HOST, b"Pa".to_vec(), 0), (PlayerId::HOST, b"Pb".to_vec(), 0)]);
        assert_eq!(net.layers[a].get_player_info(PlayerId(5)), net.layers[a].get_player_info(PlayerId(9)));
    }

    #[test]
    fn overflow_only_formats_a_message_in_exe_mode() {
        let (mut net, a, b) = pair(Mode::ExeCompatible);
        net.layers[b].write = 0x8000;
        let frame: Vec<u8> = b"Pab\x01".iter().copied().chain(std::iter::repeat_n(9, 0x9000)).collect();
        assert!(net.send_message_to_player(a, PlayerId::HOST, &frame), "the engine writes anyway");
        assert_eq!(net.overflows, 1);
        let m = net.last_overflow.clone().unwrap();
        assert!(m.starts_with("CNetLayer::SendMessageToPlayer - Message Buffer Overflow! Message Header Follows:\nSize = 36868! <P 50, a 61, b 62, _ 1, _ 9, _ 9, _ 9, _ 9>"), "{m}");
        assert!(m.ends_with(">\n"));
        // Clean mode refuses.
        let (mut net, a, b) = pair(Mode::Clean);
        net.layers[b].write = 0x8000;
        assert!(!net.send_message_to_player(a, PlayerId::HOST, &frame));
        assert_eq!(net.layers[b].write, 0x8000);
    }

    #[test]
    fn the_overflow_message_for_short_frames() {
        assert_eq!(
            overflow_message(2, b"P\x7f"),
            "CNetLayer::SendMessageToPlayer - Message Buffer Overflow! Message Header Follows:\nSize = 2! <P 50, _ 7f, _ 0, _ 0, _ 0, _ 0, _ 0, _ 0>\n"
        );
    }

    #[test]
    fn a_frame_past_the_buffer_is_refused_and_counted() {
        let (mut net, a, b) = pair(Mode::ExeCompatible);
        net.layers[b].read = 0xf000;
        net.layers[b].write = 0xf000;
        assert!(!net.send_message_to_player(a, PlayerId::HOST, &vec![1; 0x1_1000]));
        assert_eq!(net.faults, 1);
        assert_eq!(net.layers[b].write, 0xf000);
    }

    #[test]
    fn the_connect_request_bytes_match_a_recorded_one() {
        let (mut net, a, b) = pair(Mode::ExeCompatible);
        assert!(net.connect(a, b"Bad StrRef", b"", KIND_PLAYER));
        assert_eq!(net.sent[0], Sent { from: a, to: b, frame: hex("424e4353550000100a42616420537472526566") });
        assert_eq!((net.layers[a].connecting, net.layers[a].kind), (1, KIND_PLAYER));
        assert!(!net.connect(a, b"x", b"", 0x20), "already connecting");
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn a_player_connects_and_the_reply_matches_a_recorded_one() {
        let (mut net, client, server) = pair(Mode::ExeCompatible);
        let (mut cowner, mut sowner) = (Recorder::default(), Recorder::default());
        net.layers[server].start_server_mode(b"srv");
        net.connect(client, b"Bad StrRef", b"", KIND_PLAYER);
        assert_eq!(net.layers[client].connection_status(), 2, "pending");
        net.process_received_frames(server, &mut sowner, 1);
        // The server took the player, called its owner and replied.
        assert_eq!(sowner.changes, vec![(PlayerId::HOST, 1, 0)]);
        assert!(sowner.messages.is_empty());
        let info = &net.layers[server].player_info;
        assert_eq!((info.connected, info.name.as_slice(), info.player, info.game_master, info.admin), (1, &b"Bad StrRef"[..], 1, 0, 1));
        assert_eq!(net.sent[1].frame, hex("424e4352414310550000"));
        // The client reads the BNCR.
        net.process_received_frames(client, &mut cowner, 1);
        assert!(cowner.messages.is_empty());
        let c = &net.layers[client];
        assert_eq!((c.bncr_state, c.bncr_accepted, c.bncr_result, c.connection_status()), (1, 1, 1, 1));
        // The poll ends the connecting state.
        assert!(net.layers[client].update_status_loop(STATUS_POLL));
        let c = &net.layers[client];
        assert_eq!((c.connecting, c.bncr_state, c.connection_status()), (0, 0, 0));
    }

    #[test]
    fn the_flags_per_kind() {
        for (kind, flags) in [(KIND_ADMIN, (1, 0, 0)), (KIND_GAME_MASTER, (0, 1, 0)), (KIND_PLAYER, (1, 0, 1)), (0x99, (1, 0, 1))] {
            let (mut net, client, server) = pair(Mode::ExeCompatible);
            let mut owner = Recorder::default();
            net.layers[server].start_server_mode(b"s");
            net.connect(client, b"n", b"", kind);
            net.process_received_frames(server, &mut owner, 1);
            let i = &net.layers[server].player_info;
            assert_eq!((i.admin, i.game_master, i.player), flags, "kind {kind:#x}");
            // A kind that is none of the three is connected but not accepted ('P', no owner call).
            assert_eq!(owner.changes.len(), usize::from(kind != 0x99), "kind {kind:#x}");
            assert_eq!(net.sent[1].frame[5], if kind == 0x99 { b'P' } else { b'C' });
            assert_eq!(net.sent[1].frame[6], kind as u8);
        }
    }

    #[test]
    fn a_wrong_password_is_refused_but_game_still_marks_the_player_connected() {
        for mode in [Mode::ExeCompatible, Mode::Clean] {
            let (mut net, client, server) = pair(mode);
            let mut owner = Recorder::default();
            net.layers[server].start_server_mode(b"s");
            net.layers[server].password_player = b"secret".to_vec();
            net.connect(client, b"mallory", b"guess", KIND_PLAYER);
            net.process_received_frames(server, &mut owner, 1);
            assert!(owner.changes.is_empty());
            assert_eq!(net.sent[1].frame[4..6], *b"AP");
            let i = &net.layers[server].player_info;
            if mode == Mode::ExeCompatible {
                assert_eq!((i.connected, i.name.as_slice(), i.player, i.admin), (1, &b"mallory"[..], 0, 0));
            } else {
                assert_eq!((i.connected, i.name.len()), (0, 0));
            }
            // The client stays pending (a 'P' reply sets nothing).
            let mut co = Recorder::default();
            net.process_received_frames(client, &mut co, 1);
            assert_eq!(net.layers[client].connection_status(), 2);
        }
    }

    #[test]
    fn malformed_connect_requests_get_no_answer() {
        let (mut net, _a, server) = pair(Mode::ExeCompatible);
        let mut owner = Recorder::default();
        net.layers[server].start_server_mode(b"s");
        for frame in [&b"BNCSU\0\0\x10"[..], b"BNCSU\0\0\x10\x03ab", b"BNCSU\0\0\x10\x01ab"] {
            assert!(net.handle_bncs_message(server, &mut owner, PlayerId::HOST, frame));
        }
        assert!(net.sent.is_empty() && owner.changes.is_empty());
        assert_eq!(net.layers[server].player_info.connected, 0);
        // The dispatcher needs 7 bytes before it calls the handler at all.
        net.non_window_messages(server, &mut owner, PlayerId::HOST, b"BNCSU\0");
        assert!(owner.messages.is_empty());
    }

    #[test]
    fn a_name_stops_at_a_nul_and_a_long_name_wraps_its_length_byte() {
        let (mut net, client, server) = pair(Mode::ExeCompatible);
        let mut owner = Recorder::default();
        net.layers[server].start_server_mode(b"s");
        assert!(net.handle_bncs_message(server, &mut owner, PlayerId::HOST, b"BNCSU\0\0\x10\x05ab\0cd"));
        assert_eq!(net.layers[server].player_info.name, b"ab");
        let long = vec![b'n'; 300];
        assert!(net.connect(client, &long, b"", KIND_PLAYER));
        let frame = &net.sent.last().unwrap().frame;
        assert_eq!((frame.len(), frame[8]), (309, 44), "length byte 300 mod 256; the server will drop it");
        let (mut clean, c, _s) = pair(Mode::Clean);
        assert!(!clean.connect(c, &long, b"", KIND_PLAYER));
        assert!(clean.sent.is_empty() && clean.layers[c].connecting == 0);
    }

    #[test]
    fn the_bncr_handler() {
        let mut l = NetLayer::default();
        assert!(!l.handle_bncr_message(PlayerId::HOST, b"BNCRAC\x10U\0"), "9 bytes");
        assert!(l.handle_bncr_message(PlayerId::HOST, b"BNCRAC\x10U\0\0"));
        assert_eq!((l.bncr_state, l.bncr_accepted, l.bncr_result), (1, 1, 1));
        assert!(l.handle_bncr_message(PlayerId::HOST, b"BNCRXC\x10U\0\0"));
        assert_eq!((l.bncr_state, l.bncr_accepted, l.bncr_result), (1, 1, 0));
        let mut l = NetLayer::default();
        assert!(l.handle_bncr_message(PlayerId::HOST, b"BNCRAP\x10U\0\0"));
        assert_eq!((l.bncr_state, l.bncr_accepted, l.bncr_result), (0, 0, 0));
    }

    #[test]
    fn status_and_the_poll() {
        let mut l = NetLayer::default();
        assert_eq!(l.connection_status(), 0);
        assert!(!l.cancel_connect());
        l.connecting = 1;
        assert_eq!(l.connection_status(), 2);
        // Only the poll value ends it.
        l.bncr_state = 1;
        l.bncr_accepted = 0;
        assert!(l.update_status_loop(1));
        assert_eq!(l.connecting, 1);
        assert!(l.update_status_loop(STATUS_POLL));
        assert_eq!(l.connecting, 0);
        // Still pending: stays.
        l.connecting = 1;
        l.bncr_state = 0;
        l.update_status_loop(STATUS_POLL);
        assert_eq!(l.connecting, 1);
    }

    #[test]
    fn server_mode_and_the_passwords() {
        let mut l = NetLayer::default();
        assert!(!l.end_server_mode());
        l.password_admin = b"x".to_vec();
        assert!(l.start_server_mode(b"name\0junk"));
        assert_eq!(l.server_name, b"name");
        assert!(l.password_admin.is_empty());
        assert!(!l.start_server_mode(b"other"));
        assert_eq!(l.server_name, b"name");
        assert!(l.end_server_mode());
    }

    #[test]
    fn bn_frames_are_consumed_and_other_direct_frames_reach_the_owner_with_flag_one() {
        let (mut net, a, b) = pair(Mode::ExeCompatible);
        let mut owner = Recorder::default();
        // Not in server mode, not connecting: swallowed.
        net.send_message_to_player(a, PlayerId::HOST, b"BNCSU\0\0\x10\x00");
        net.send_message_to_player(a, PlayerId::HOST, b"BNXL\x01");
        net.send_message_to_player(a, PlayerId::HOST, b"PQ");
        net.process_received_frames(b, &mut owner, 1);
        assert_eq!(owner.messages, vec![(PlayerId::HOST, b"PQ".to_vec(), 0)]);
        net.non_window_messages(b, &mut owner, PlayerId(7), b"PZ");
        assert_eq!(owner.messages[1], (PlayerId(7), b"PZ".to_vec(), 1));
        // A one-byte "B" is not a handshake frame.
        net.non_window_messages(b, &mut owner, PlayerId::HOST, b"B");
        assert_eq!(owner.messages[2], (PlayerId::HOST, b"B".to_vec(), 1));
    }

    #[test]
    fn construct_keeps_the_ring_and_the_offsets() {
        let (mut net, a, _b) = pair(Mode::ExeCompatible);
        net.layers[a].read = 12;
        net.layers[a].write = 20;
        net.layers[a].server_mode = 1;
        net.layers[a].player_info.name = b"z".to_vec();
        net.construct(a);
        let l = &net.layers[a];
        assert_eq!((l.read, l.write, l.server_mode, l.peer, l.initialised), (12, 20, 1, None, 0));
        assert!(l.player_info.name.is_empty());
    }

    /// The model's owner is owner.rs's: a `RecordingOwner` sees the calls the game's owner gets
    /// (PlayerListChange(0, 1, 0) from an accepted BNCS, HandleMessage with flag 0 from the ring and
    /// flag 1 from NonWindowMessages), and what it sends through `out` goes through the layer.
    #[test]
    fn the_one_owner_is_called_as_expected_is_and_answers_through_the_layer() {
        use crate::owner::{Call, RecordingOwner};
        let (mut net, client, server) = pair(Mode::ExeCompatible);
        net.layers[server].start_server_mode(b"srv");
        net.connect(client, b"Ann", b"", KIND_PLAYER);
        let mut owner = RecordingOwner { reply: Some(b"p-reply".to_vec()), returns: 7, ..RecordingOwner::default() };
        net.process_received_frames(server, &mut owner, 1);
        assert_eq!(owner.calls, vec![Call::PlayerListChange { player: PlayerId::HOST, joined: true, flags: 0 }]);
        // A game frame from the ring: flag 0, and the owner's reply lands in the peer's ring.
        net.send_message_to_player(client, PlayerId::SERVER, b"p\x01\x00");
        net.process_received_frames(server, &mut owner, 1);
        assert_eq!(owner.calls[1], Call::HandleMessage { player: PlayerId::HOST, frame: b"p\x01\x00".to_vec(), flags: 0 });
        // A frame handed to NonWindowMessages that is not "BN": flag 1.
        net.non_window_messages(server, &mut owner, PlayerId(3), b"PZ");
        assert_eq!(owner.calls[2], Call::HandleMessage { player: PlayerId(3), frame: b"PZ".to_vec(), flags: 1 });
        let mut at_client = RecordingOwner::default();
        net.process_received_frames(client, &mut at_client, 1);
        let heard: Vec<&Vec<u8>> =
            at_client.calls.iter().filter_map(|c| if let Call::HandleMessage { frame, .. } = c { Some(frame) } else { None }).collect();
        assert_eq!(heard, vec![&b"p-reply".to_vec(), &b"p-reply".to_vec()], "one reply per frame the server's owner handled");
    }

    #[test]
    fn the_layers_outbound_sends_into_the_peer_and_answers_the_player_info() {
        let (mut net, a, b) = pair(Mode::ExeCompatible);
        net.layers[a].player_info.name = b"Bad StrRef".to_vec();
        {
            let mut out = LayerOutbound::new(&mut net, a);
            assert_eq!(out.player_info(PlayerId(9)).map(|i| i.name), Some(b"Bad StrRef".to_vec()), "the one record, whatever the id");
            assert_eq!(out.send(PlayerId::ADMIN, b"Sx".to_vec()), Ok(()));
            out.close(PlayerId(1)); // a layer has no connections to end
        }
        assert_eq!(net.sent.last().map(|s| (s.from, s.to, s.frame.clone())), Some((a, b, b"Sx".to_vec())));
        // Without a peer nothing is there to send to.
        net.layers[a].set_peer(None);
        assert_eq!(LayerOutbound::new(&mut net, a).send(PlayerId::HOST, b"x".to_vec()), Err(SendError::NoSuchPlayer));
        // A transport's outbox has no layer to ask.
        let mut memory = crate::memory::MemoryNet::new(1).host();
        let outbox = crate::owner::Outbox::new(&mut memory, &[]);
        assert!(outbox.player_info(PlayerId::HOST).is_none());
    }

    #[test]
    fn a_corrupt_length_stops_the_reader_without_panicking() {
        let (mut net, _a, b) = pair(Mode::ExeCompatible);
        let mut owner = Recorder::default();
        net.layers[b].write = 8;
        net.layers[b].ring_mut()[..4].copy_from_slice(&0xffff_fff0u32.to_le_bytes());
        net.process_received_frames(b, &mut owner, 1);
        assert_eq!(net.faults, 1);
        assert_eq!(net.layers[b].read, net.layers[b].write);
    }
}
