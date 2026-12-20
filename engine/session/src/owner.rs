//! tsl-session/src/owner.rs
use crate::netlayer::PlayerInfo;
use crate::transport::{SendError, Transport};
use tsl_net::ids::PlayerId;

/// What an owner may do to the network while it handles a call: send a frame to a player (an
/// `ALL_CLIENTS` target is expanded to the joined guests, as in the router) or end a connection.
pub trait Outbound {
    fn send(&mut self, to: PlayerId, frame: Vec<u8>) -> Result<(), SendError>;
    fn close(&mut self, player: PlayerId);

    /// What `GetPlayerInfo(player)` answers on the net layer this owner sits under (the game's owner
    /// reaches the layer through its own pointer; the CNetLayer model hands it through here). An
    /// outbound with no such layer, a transport's `Outbox`, declines.
    fn player_info(&self, _player: PlayerId) -> Option<PlayerInfo> {
        None
    }
}

/// What a net layer calls on whoever owns it (the engine: CServerExoAppInternal or
/// CClientExoAppInternal, dispatch table slots 0 and 1).
pub trait Owner {
    /// Slot 0, `PlayerListChange(player, connected, flags)`: `joined` true when the player has
    /// become part of the game (the BNCS accepted on the server, the BNCR on the client), false
    /// when it left. `flags` is the game's fourth argument (0 at every call site found). The
    /// return is passed through as the game's. It carries no creature: see `SimServer` below.
    fn player_list_change(&mut self, out: &mut dyn Outbound, player: PlayerId, joined: bool, flags: u32) -> u32;

    /// Slot 1, `HandleMessage(player, frame, flags)`: a game frame ('p' or 's' to a server, 'P' to a
    /// client). Never a BN frame. Our code passes `flags` = 0 for every frame, ring or remote.
    /// The return is the game's.
    fn handle_message(&mut self, out: &mut dyn Outbound, player: PlayerId, frame: &[u8], flags: u32) -> u32;
}

/// The `Outbound` a net layer builds for an owner call: the transport, and the players an
/// `ALL_CLIENTS` target expands to (the joined guests; the host's own ring is the model's, not the
/// transport's). It borrows the transport and the joined list, not the owner, so the owner can be
/// borrowed mutably at the same time.
pub struct Outbox<'a, T: Transport + ?Sized> {
    transport: &'a mut T,
    joined: &'a [PlayerId],
}

impl<'a, T: Transport + ?Sized> Outbox<'a, T> {
    pub fn new(transport: &'a mut T, joined: &'a [PlayerId]) -> Self {
        Outbox { transport, joined }
    }
}

impl<T: Transport + ?Sized> Outbound for Outbox<'_, T> {
    /// To one player as it is; to `ALL_CLIENTS` once per joined guest (the first error is
    /// returned, every guest is still tried). Any other special id is `NoSuchPlayer`.
    fn send(&mut self, to: PlayerId, frame: Vec<u8>) -> Result<(), SendError> {
        if to == PlayerId::ALL_CLIENTS {
            let mut first = Ok(());
            for &p in self.joined {
                if let Err(e) = self.transport.send(p, frame.clone()) {
                    first = first.and(Err(e));
                }
            }
            first
        } else if to.is_special() {
            Err(SendError::NoSuchPlayer)
        } else {
            self.transport.send(to, frame)
        }
    }

    fn close(&mut self, player: PlayerId) {
        self.transport.close(player);
    }
}

/// What a [`RecordingOwner`] was called with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    PlayerListChange { player: PlayerId, joined: bool, flags: u32 },
    HandleMessage { player: PlayerId, frame: Vec<u8>, flags: u32 },
}

/// An owner that records its calls and answers none (for tests of the layers above the transport).
/// `reply` frames, when set, are sent back to the calling player from `handle_message`.
#[derive(Default)]
pub struct RecordingOwner {
    pub calls: Vec<Call>,
    pub reply: Option<Vec<u8>>,
    pub returns: u32,
}

impl Owner for RecordingOwner {
    fn player_list_change(&mut self, _out: &mut dyn Outbound, player: PlayerId, joined: bool, flags: u32) -> u32 {
        self.calls.push(Call::PlayerListChange { player, joined, flags });
        self.returns
    }

    fn handle_message(&mut self, out: &mut dyn Outbound, player: PlayerId, frame: &[u8], flags: u32) -> u32 {
        self.calls.push(Call::HandleMessage { player, frame: frame.to_vec(), flags });
        if let Some(reply) = &self.reply {
            let _ = out.send(player, reply.clone());
        }
        self.returns
    }
}
