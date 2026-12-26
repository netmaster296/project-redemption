//! tsl-session/src/bnx.rs
//!
//! The registry of our frame kinds (letter, direction, delivery, the form of the ids in the body)
//! `classify`, the two routes net.rs uses, and the codecs: one pure `encode` and a total `decode`
//! per kind, in the submodules below. The DLL's modules keep the game-memory side and call them.

pub mod codec;
pub mod envelope;
pub mod hello;
pub mod inventory;
pub mod map;
pub mod mirror;
pub mod replica;
pub mod small;
pub mod store;
pub mod switch;
pub mod talk;

pub use codec::DecodeError;

/// The three bytes every one of our frames starts with, then a letter.
pub const PREFIX: &[u8; 3] = b"BNX";

pub const PROTOCOL: u8 = 6;

/// Who may send a kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Guest to host only.
    ToHost,
    /// Host to guest only.
    ToGuest,
    /// Either way.
    Both,
}

/// Which form of object id a kind's body carries: the server's, or
/// the client's, which is the same with bit 31 set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdForm {
    /// The body holds no object id.
    None,
    /// **Client** ids (bit 31 set).
    Client,
    /// **Server** ids.
    Server,
    /// Both: see the kind's module for which field is which.
    Mixed,
}

/// What the transport may do with a queued frame of this kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// Never dropped, never reordered.
    Reliable,
    /// A later frame of the same kind whose `len` bytes from `start` (counted from the frame's
    /// first byte) are equal supersedes this one while it is still queued: the **older frame is
    /// dropped** and the newer keeps its own queue position (what `coop_remote::coalesce` does; it
    /// does not take the older one's place).
    LatestWins { start: u8, len: u8 },
    /// Never dropped, in order, but not counted against `OUTBOX_LIMIT` (section 2): the save
    /// stream. Its sender paces itself on `Transport::queued`.
    Bulk,
}

/// Our frame kinds. The discriminant is the tag's letter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum BnxKind {
    Sources = b'K',
    Move = b'P',
    RequestGame = b'R',
    SaveChunk = b'F',
    SaveDone = b'D',
    Subareas = b'S',
    ModuleHold = b'M',
    ClearActions = b'C',
    AssignControl = b'A',
    Inventory = b'I',
    Talk = b'T',
    TalkSkip = b'V',
    ReplicaValues = b'U',
    Ping = b'L',
    Hello = b'H',
    /// The pause state (coop_pause.rs): the host tells every guest a pause kind and its state; a
    /// guest asks the host for the player pause (kind 2).
    Pause = b'Z',
    /// The host answers a refused move with its creature's real position and facing
    /// (net.rs `correct_guest`), so the guest's view snaps back.
    Correct = b'Q',
    /// A guest's store (coop_store.rs): the host opens a store on a guest's screen with the
    /// store's contents, a guest's buy and sell go to the host as requests and the host answers
    /// each; the guest tells the host when it closes the screen. Also the inventory test's state
    /// digest, guest to host. Frame bodies: coop_store/wire.rs.
    Store = b'W',
    /// A guest asks the host to move the character it controls (coop_switch.rs): body = kind u8
    /// (0 the next living free member, 1 the creature named, 2 a test report of the creature the
    /// guest's client controls) then a server id u32 (0 for kind 0), and for kind 0 the server ids of
    /// the guest's client party slots in slot order (up to 4 u32). The host answers a granted
    /// switch with a BNXA; a refusal is only logged on the host.
    Switch = b'J',
    /// The host tells a guest the floating note the game's server shows only the host's own client
    /// (coop_guest_combat.rs): a creature's client id, a note kind and an amount (the damage the
    /// guest's creature dealt or took, a heal, a miss). The guest's client shows it as the host's
    /// does for the host's own creature.
    Note = b'N',
    /// The party's explored map (coop_guest_map.rs): the host sends each guest the module's whole
    /// explored block when it changes, and the guest ORs it into its replica's area map. Body: map.rs.
    /// Y, not G: keeps B, G and E for the conform design (the build offer, the audit, the globals).
    Map = b'Y',
    /// An echo of what a copy's client did to a creature (coop_mirror.rs, E for echo): either
    /// direction. A guest's flourish (the X key) goes to the host, which does the same to its client
    /// object of the guest's creature and relays it to the other guests that hold it; the host
    /// sends its own flourish, a script's CreatureFlourishWeapon, SetLightsaberPowered,
    /// EnableRendering and CancelCombat's combat mode to the guests that hold the creature. Body: a sub-kind byte, a server id u32
    /// and the sub-kind's fields (tsl-session bnx/mirror.rs).
    Mirror = b'E',
    /// The conform audit: the host's Mark (per object a group
    /// mask and a salted digest of what the guest's client should hold), the guest's Report of what differs, its Want
    /// (advice) and the host's Why. Either way. Droppable: a Mark is superseded by the next, so the key is the kind byte.
    /// Ids are server ids. Body: a kind byte, then conform/sync.rs.
    Sync = b'G',
    /// The game's globals, host to guest: the table's
    /// values whole, or a digest of them. Reliable. No object ids. Body: a kind byte, then conform/globals.rs.
    Globals = b'O',
    /// The envelope (protocol 6): X was the last free letter, so the kinds after it are its sub-kinds (a sub-kind
    /// byte, then the sub-kind's body; envelope.rs). Host to guest; the newest frame of a (sub-kind, u32 key)
    /// supersedes an older one still queued; server ids. Sub-kind 1: the action queue strip of the creature a
    /// guest controls (coop_action_queue.rs), sent only to a guest that asked for it (BNXL `Accepts`).
    Envelope = b'X',
}

impl BnxKind {
    /// Every kind. The unit test checks that it holds each variant once.
    pub const ALL: [BnxKind; 25] = [
        BnxKind::Sources,
        BnxKind::Move,
        BnxKind::RequestGame,
        BnxKind::SaveChunk,
        BnxKind::SaveDone,
        BnxKind::Subareas,
        BnxKind::ModuleHold,
        BnxKind::ClearActions,
        BnxKind::AssignControl,
        BnxKind::Inventory,
        BnxKind::Talk,
        BnxKind::TalkSkip,
        BnxKind::ReplicaValues,
        BnxKind::Ping,
        BnxKind::Hello,
        BnxKind::Pause,
        BnxKind::Correct,
        BnxKind::Store,
        BnxKind::Switch,
        BnxKind::Note,
        BnxKind::Map,
        BnxKind::Mirror,
        BnxKind::Sync,
        BnxKind::Globals,
        BnxKind::Envelope,
    ];

    /// Letters that were a kind once and must not come back with another meaning. Empty.
    pub const RETIRED: [u8; 0] = [];

    pub const fn letter(self) -> u8 {
        self as u8
    }

    /// `b"BNXK"` and so on.
    pub const fn tag(self) -> [u8; 4] {
        [b'B', b'N', b'X', self as u8]
    }

    pub fn from_letter(letter: u8) -> Option<BnxKind> {
        BnxKind::ALL.into_iter().find(|k| k.letter() == letter)
    }

    pub const fn direction(self) -> Direction {
        match self {
            BnxKind::Sources
            | BnxKind::SaveChunk
            | BnxKind::SaveDone
            | BnxKind::ModuleHold
            | BnxKind::AssignControl
            | BnxKind::Inventory
            | BnxKind::Talk
            | BnxKind::ReplicaValues
            | BnxKind::Correct
            | BnxKind::Note
            | BnxKind::Map
            | BnxKind::Globals
            | BnxKind::Envelope => Direction::ToGuest,
            BnxKind::Move
            | BnxKind::RequestGame
            | BnxKind::Subareas
            | BnxKind::ClearActions
            | BnxKind::TalkSkip
            | BnxKind::Switch => Direction::ToHost,
            BnxKind::Ping | BnxKind::Hello | BnxKind::Pause | BnxKind::Store | BnxKind::Mirror | BnxKind::Sync => Direction::Both,
        }
    }

    pub const fn delivery(self) -> Delivery {
        match self {
            // net.rs `movement_frame`: tag, creature id, ...; BNXS carries its own from/to and
            // is not superseded.
            BnxKind::Move => Delivery::LatestWins { start: 4, len: 4 },
            // map.rs: each frame is the whole block, so the newest supersedes (the key is the version byte).
            BnxKind::Map => Delivery::LatestWins { start: 4, len: 1 },
            // conform/sync.rs: the byte after the tag is the kind (Mark, Report, Want, Why); a newer frame of a kind
            // supersedes an older one still queued.
            BnxKind::Sync => Delivery::LatestWins { start: 4, len: 1 },
            // envelope.rs: the sub-kind byte and the u32 after it (the action queue strip's creature), so one strip
            // per creature waits in a queue, the newest.
            BnxKind::Envelope => Delivery::LatestWins { start: 4, len: 5 },
            BnxKind::SaveChunk => Delivery::Bulk,
            _ => Delivery::Reliable,
        }
    }

    /// The form of the object ids in the body, read from the code that writes and reads each kind.
    /// BNXC masks the top bit on the host, BNXA on the guest, BNXQ is compared masked: for those
    /// the form the sender writes is what is listed.
    pub const fn id_form(self) -> IdForm {
        match self {
            // The creature id at bytes 4..8 is the client's (the host masks it before it looks the
            // creature up); the correction carries the server id the host knows it by.
            BnxKind::Move | BnxKind::Subareas | BnxKind::ClearActions | BnxKind::Note => IdForm::Client,
            // The store's and the items' ids are server ids (the replica holds them at the host's), the pc the guest's creature too.
            BnxKind::Correct
            | BnxKind::AssignControl
            | BnxKind::Inventory
            | BnxKind::TalkSkip
            | BnxKind::ReplicaValues
            | BnxKind::Store
            | BnxKind::Switch
            | BnxKind::Mirror
            | BnxKind::Sync
            | BnxKind::Envelope => IdForm::Server,
            // A conversation is keyed by its server id; what a guest's GUI is driven with is client ids.
            BnxKind::Talk => IdForm::Mixed,
            BnxKind::Sources
            | BnxKind::RequestGame
            | BnxKind::SaveChunk
            | BnxKind::SaveDone
            | BnxKind::ModuleHold
            | BnxKind::Ping
            | BnxKind::Hello
            | BnxKind::Map
            | BnxKind::Globals
            | BnxKind::Pause => IdForm::None,
        }
    }

    /// May `sender` (`to_host`: a guest sending to the host) send this kind?
    pub const fn allowed(self, to_host: bool) -> bool {
        match self.direction() {
            Direction::Both => true,
            Direction::ToHost => to_host,
            Direction::ToGuest => !to_host,
        }
    }
}

/// What a frame is, by its first bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameClass {
    /// 'p': a player-to-server game message (tsl-net `toserver`).
    GameToServer,
    /// 'P': a server-to-player game message (tsl-net `client`).
    GameToPlayer,
    /// `PRC` + kind byte: standalone co-op frames (`crate::coop`).
    Coop(u8),
    /// 's' and 'S' (the
    /// client-side counterpart, **assumed**, to be verified in wave 2). Goes to the owner.
    Admin,
    /// `BN` + not `X`: CNetLayer's own (BNCS, BNCR).
    NetLayer,
    /// `BNX` + a registered letter.
    Bnx(BnxKind),
    /// `BNX` + a letter that is not registered. Exe-compatible mode keeps today's behaviour per
    /// side (host: logged and dropped; guest: handed to `NonWindowMessages` as any `BN` +
    /// non-`X` frame is); clean mode logs once and drops. The router (section 3) decides.
    UnknownBnx(u8),
    /// Anything else, an empty frame included. Exe-compatible mode hands it to the owner's
    /// `handle_message`, as today (any frame not starting with `BN` goes there); clean mode logs
    /// once and drops.
    Unknown,
}

/// The routing every receiving side shares (net.rs's two `starts_with` chains).
pub fn classify(frame: &[u8]) -> FrameClass {
    match frame {
        [b'p', ..] => FrameClass::GameToServer,
        [b'P', b'R', b'C', kind, ..] => FrameClass::Coop(*kind),
        [b'P', ..] => FrameClass::GameToPlayer,
        [b's', ..] | [b'S', ..] => FrameClass::Admin,
        [b'B', b'N', b'X', letter, ..] => match BnxKind::from_letter(*letter) {
            Some(kind) => FrameClass::Bnx(kind),
            None => FrameClass::UnknownBnx(*letter),
        },
        [b'B', b'N', ..] => FrameClass::NetLayer,
        _ => FrameClass::Unknown,
    }
}

// --- what net.rs does with a frame, in exe-compatible mode ----------------------------------------

/// Where the host's `serve_guests` sends a frame from a guest (before the detached-guest check and the
/// game-frame policy, which stay in the runtime). Exe-compatible mode: it is exactly what net.rs's
/// `starts_with` chain did, so every frame goes where it went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostRoute {
    /// `BNCS`: the join handshake (HandleBNCSMessage for a remote player).
    Join,
    /// A registered kind the host handles from a guest.
    Handle(BnxKind),
    /// Any other `BN` frame (another handshake, a kind that only a host sends, an unregistered
    /// letter): logged and dropped.
    Unexpected,
    /// Not a `BN` frame: a game frame (or nothing known) for the owner, after the detach check.
    Game,
}

/// The kinds the host handles from a guest in `serve_guests`.
pub const HOST_HANDLES: [BnxKind; 11] = [
    BnxKind::Move,
    BnxKind::Subareas,
    BnxKind::RequestGame,
    BnxKind::ClearActions,
    BnxKind::TalkSkip,
    BnxKind::Ping,
    BnxKind::Pause,
    BnxKind::Store,
    BnxKind::Switch,
    BnxKind::Mirror,
    BnxKind::Sync,
];

pub fn host_route(frame: &[u8]) -> HostRoute {
    match classify(frame) {
        FrameClass::NetLayer if frame.starts_with(b"BNCS") => HostRoute::Join,
        FrameClass::Bnx(kind) if HOST_HANDLES.contains(&kind) => HostRoute::Handle(kind),
        FrameClass::NetLayer | FrameClass::Bnx(_) | FrameClass::UnknownBnx(_) => HostRoute::Unexpected,
        FrameClass::GameToServer | FrameClass::GameToPlayer | FrameClass::Coop(_) | FrameClass::Admin | FrameClass::Unknown => HostRoute::Game,
    }
}

/// Where the guest's `receive_from_host` sends a frame from the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestRoute {
    /// A registered kind the guest applies on the game's thread.
    Handle(BnxKind),
    /// Any other `BN` frame (BNCR, an unhandled kind, an unregistered letter): CNetLayer's
    /// NonWindowMessages. (BNXF/BNXD/BNXM/BNXH are the reader thread's and normally never arrive.)
    NetLayer,
    /// Not a `BN` frame: the owner's HandleMessage.
    Game,
}

/// The kinds the guest handles in `receive_from_host`.
pub const GUEST_HANDLES: [BnxKind; 15] = [
    BnxKind::Sources,
    BnxKind::AssignControl,
    BnxKind::Inventory,
    BnxKind::Talk,
    BnxKind::ReplicaValues,
    BnxKind::Ping,
    BnxKind::Pause,
    BnxKind::Correct,
    BnxKind::Store,
    BnxKind::Note,
    BnxKind::Map,
    BnxKind::Mirror,
    BnxKind::Sync,
    BnxKind::Globals,
    BnxKind::Envelope,
];

pub fn guest_route(frame: &[u8]) -> GuestRoute {
    match classify(frame) {
        FrameClass::Bnx(kind) if GUEST_HANDLES.contains(&kind) => GuestRoute::Handle(kind),
        FrameClass::NetLayer | FrameClass::Bnx(_) | FrameClass::UnknownBnx(_) => GuestRoute::NetLayer,
        FrameClass::GameToServer | FrameClass::GameToPlayer | FrameClass::Coop(_) | FrameClass::Admin | FrameClass::Unknown => GuestRoute::Game,
    }
}

/// `Delivery::LatestWins`'s key of a frame: its kind and the `len` bytes from `start`, or `None` when
/// the frame is not of such a kind or too short to hold the key (such a frame is never superseded,
/// as `coop_remote::coalesce` treats a BNXP shorter than 8 bytes).
pub fn latest_wins_key(frame: &[u8]) -> Option<(BnxKind, &[u8])> {
    let FrameClass::Bnx(kind) = classify(frame) else { return None };
    let Delivery::LatestWins { start, len } = kind.delivery() else { return None };
    let (start, len) = (start as usize, len as usize);
    Some((kind, frame.get(start..start + len)?))
}

/// Coalescing key shared by `TcpTransport` and `MemoryTransport`: covers both BNX `LatestWins`
/// frames and standalone co-op high-frequency state frames (`PRCM` GuestMove and `PRCR` Replica).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoalesceKey<'a> {
    Bnx(BnxKind, &'a [u8]),
    Coop(u8),
}

/// Returns the coalescing key for `frame` if a newer frame with the same key supersedes it.
pub fn coalesce_key(frame: &[u8]) -> Option<CoalesceKey<'_>> {
    if let Some((kind, slice)) = latest_wins_key(frame) {
        return Some(CoalesceKey::Bnx(kind, slice));
    }
    match classify(frame) {
        FrameClass::Coop(k @ (b'M' | b'R')) => Some(CoalesceKey::Coop(k)),
        _ => None,
    }
}

/// Drops every frame a later frame of the same `latest_wins_key` supersedes; the newer keeps its
/// own place. For BNXP and BNXS the same result as `coop_remote::coalesce` (the runtime, kept until the TCP
/// transport moves). BNXY (`Delivery::LatestWins` on `Map`) is superseded only here: the runtime legacy writer
/// coalesces BNXP alone and sends every BNXY, which is harmless (at most 4 a second, each the whole state).
pub fn coalesce(batch: &mut Vec<Vec<u8>>) {
    let mut keep = vec![true; batch.len()];
    let mut seen: Vec<(BnxKind, &[u8])> = Vec::new();
    for (i, f) in batch.iter().enumerate().rev() {
        if let Some(key) = latest_wins_key(f) {
            if seen.contains(&key) {
                keep[i] = false;
            } else {
                seen.push(key);
            }
        }
    }
    let mut i = 0;
    batch.retain(|_| {
        i += 1;
        keep[i - 1]
    });
}

#[cfg(test)]
mod tests;
