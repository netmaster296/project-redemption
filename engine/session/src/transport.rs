//! tsl-session/src/transport.rs
use tsl_net::ids::PlayerId;

/// No frame is longer than this (net.rs `MAX_FRAME`): the TCP implementation drops a connection
/// that announces more, `send` refuses more.
pub const MAX_FRAME: usize = 1 << 24;

/// Bytes of **non-bulk** frames a player's outbox may hold before `send` answers `Full` (a
/// proposal). `Delivery::Bulk` frames (the save stream) count in `queued` but never against this
/// limit. The TCP implementation counts bytes from the first day. The figure was checked against
/// measured save sizes and the normal traffic around them; it is
/// not enforced in the runtime yet (net.rs passes `usize::MAX`) until savesync paces on `queued`
/// (see "Bulk and the limit" below).
pub const OUTBOX_LIMIT: usize = 64 << 20;

/// What a link has carried, for the status and stats lines (`coop_remote`'s `session_in` on the
/// reader thread, `session_out` per flushed batch, and the open/end record). Counters only grow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkStats {
    pub frames_in: u64,
    pub bytes_in: u64,
    pub frames_out: u64,
    pub bytes_out: u64,
    /// Write batches flushed (one `write` of everything queued).
    pub batches_out: u64,
    /// Frames dropped by `LatestWins`.
    pub coalesced: u64,
}

/// Why a connection ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloseReason {
    /// `Transport::close` (a refused join, a shutdown): what was queued before it was sent.
    Local,
    /// The peer closed cleanly.
    Remote,
    /// A read or write failed, or the peer announced a frame over `MAX_FRAME`.
    Error(String),
}

/// What the transport reports, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A peer is connected as `player` (host: the lowest free guest number; guest: always
    /// `PlayerId::HOST`). `peer` is its address, for logs. Nothing has been exchanged yet:
    /// "joined" (BNCS accepted) is the session's state, not the transport's.
    Connected { player: PlayerId, peer: String },
    /// One whole frame, as the peer sent it.
    Frame { player: PlayerId, frame: Vec<u8> },
    /// The connection is over. Nothing more arrives for `player`, and its number may be handed
    /// to a new `Connected` only after this event has been returned by `poll`.
    /// `stats` are the link's final counters (the `session_end` record).
    Closed { player: PlayerId, reason: CloseReason, stats: LinkStats },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendError {
    /// Not connected (never, or `Closed` was already reported).
    NoSuchPlayer,
    /// Zero bytes: a frame has at least its first byte (the empty frame was net.rs's in-band
    /// close order; that is `close` now).
    Empty,
    /// Longer than `MAX_FRAME`.
    TooLarge(usize),
    /// The outbox holds `OUTBOX_LIMIT` bytes already. The frame was **not** queued.
    Full,
}

/// Frames between this process and its peers: the host has up to `max_guests` of them, a guest
/// has one (`PlayerId::HOST`). Called on the game's thread (or the sim's single thread) only;
/// an implementation that has threads of its own keeps them behind this.
///
/// Guarantees, which the in-memory implementation also has and the tests rely on:
/// - **Per player, order is kept**: the peer sees frames in the order of `send`; `poll` returns
/// a player's frames in the order they arrived, and `Connected` before its first `Frame` and
/// `Closed` after its last. Across players `poll` returns arrival order, nothing more.
/// - **Nothing is dropped except as a kind permits**: a queued frame is delivered unless the
/// connection ends, or its kind is `Delivery::LatestWins` (bnx.rs) and a later frame with the
/// same key was queued before it went out (today only BNXP). The semantics are
/// `coop_remote::coalesce`'s, not "replace in place": **the older frame is dropped and the
/// newer keeps its own queue position**, so a BNXP queued after a BNXS stays after it. (Replacing
/// in place would put the newer position before the BNXS.) A test on the recorded exchange pins
/// it: coalescing a captured batch gives the same frames in the same order as `coalesce`.
/// - **`send` never blocks.** Back-pressure is `Err(Full)`; the caller decides: a droppable
/// kind is skipped, a kind that may not be dropped ends the player (the session calls
/// `close` and logs why). `Delivery::Bulk` frames never get `Full`; their sender paces itself on
/// `queued` so as not to bury the other traffic behind them.
pub trait Transport {
    /// Queues a frame for one connected player.
    fn send(&mut self, to: PlayerId, frame: Vec<u8>) -> Result<(), SendError>;

    /// Ends one connection: what is queued is sent first (and the peer is given time to read it
    /// before the socket goes), then `Closed { reason: Local }` is reported.
    fn close(&mut self, player: PlayerId);

    /// Appends everything that happened since the last call, in order. Never blocks.
    fn poll(&mut self, into: &mut Vec<Event>);

    /// Bytes queued for `player` and not yet handed to the connection.
    fn queued(&self, player: PlayerId) -> usize;

    /// The connected players, in connection order.
    fn players(&self) -> Vec<PlayerId>;

    /// The counters of a connected player's link (the status and stats code reads these instead of
    /// counting itself); `None` once `Closed` has been returned.
    fn stats(&self, player: PlayerId) -> Option<LinkStats>;
}

/// A hook run **on the reading side's thread** on every frame before it is queued for `poll`;
/// `true` consumes the frame (it is never reported). It exists for the cases that cannot wait for
/// the game's thread, all on the guest: the save stream and the module hold (`savesync::guest_frame`
/// handles BNXM, BNXF and BNXD: it must run before the save that follows, clears the received flag
/// and the incoming files and calls `coop_travel::hold`) and the preflight verdict
/// (`coop_preflight::guest_frame`, BNXH). It must be cheap and must not touch game memory.
pub type Tap = Box<dyn FnMut(PlayerId, &[u8]) -> bool + Send>;

/// Implemented by the transports that read on threads of their own.
pub trait Tapped: Transport {
    fn set_tap(&mut self, tap: Tap);
}
