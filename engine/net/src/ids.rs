//! tsl-net/src/ids.rs
use std::fmt;

/// Bit 31: set on an object id the client knows.
pub const CLIENT_BIT: u32 = 0x8000_0000;
/// OBJECT_INVALID, on both sides.
pub const OBJECT_INVALID: u32 = 0x7f00_0000;

/// An object id in the server's array. Bit 31 is clear; `INVALID` is never allocated.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct ServerId(pub u32);

/// An object id in the client's array: the server's with bit 31 set. `INVALID` is the same
/// number as the server's. What a decoder reads off the wire and the game's client objects
/// key on; never mix it with a `ServerId` without `.server` / `.client`.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct ClientId(pub u32);

impl ServerId {
    pub const INVALID: ServerId = ServerId(OBJECT_INVALID);

    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn is_invalid(self) -> bool {
        self.0 == OBJECT_INVALID
    }

    /// Can name an object: bit 31 clear and not OBJECT_INVALID.
    pub const fn is_object(self) -> bool {
        self.0 & CLIENT_BIT == 0 && self.0 != OBJECT_INVALID
    }

    /// `WriteOBJECTIDServer`: bit 31 set, OBJECT_INVALID as is.
    pub const fn client(self) -> ClientId {
        if self.0 == OBJECT_INVALID { ClientId::INVALID } else { ClientId(self.0 | CLIENT_BIT) }
    }
}

impl ClientId {
    pub const INVALID: ClientId = ClientId(OBJECT_INVALID);

    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn is_invalid(self) -> bool {
        self.0 == OBJECT_INVALID
    }

    /// Can name an object: bit 31 set, and not 0xff000000 (the server's OBJECT_INVALID).
    /// 0 and every other number with bit 31 clear is not an id (0 is what a short read gives).
    pub const fn is_object(self) -> bool {
        self.0 & CLIENT_BIT != 0 && self.0 != (OBJECT_INVALID | CLIENT_BIT)
    }

    /// `Reader::object_id`: bit 31 cleared, OBJECT_INVALID kept. For every `ServerId` s with
    /// bit 31 clear, `s.client.server == s`; for every client id c with `is_object`,
    /// `c.server.client == c`.
    pub const fn server(self) -> ServerId {
        if self.0 == OBJECT_INVALID { ServerId::INVALID } else { ServerId(self.0 & !CLIENT_BIT) }
    }
}

impl From<ServerId> for ClientId {
    fn from(id: ServerId) -> ClientId {
        id.client()
    }
}

impl From<ClientId> for ServerId {
    fn from(id: ClientId) -> ServerId {
        id.server()
    }
}

impl From<ServerId> for u32 {
    fn from(id: ServerId) -> u32 {
        id.0
    }
}

impl From<ClientId> for u32 {
    fn from(id: ClientId) -> u32 {
        id.0
    }
}

// `Debug` prints the raw number with its side, so a log line says which id it holds.
impl fmt::Debug for ServerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "s{:#x}", self.0)
    }
}

impl fmt::Debug for ClientId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "c{:#x}", self.0)
    }
}

/// Everything from here up is reserved for the game's broadcast and service ids.
pub const PLAYER_RESERVED: u32 = 0xffff_ff00;

/// CNetLayer's player id. The host's numbering: 0 is the host's own player, 1.. its guests.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct PlayerId(pub u32);

impl PlayerId {
    /// The host's own player; on a guest, the one peer (the host).
    pub const HOST: PlayerId = PlayerId(0);
    /// PLAYERID_ALL_CLIENTS: every joined player, the host's included.
    pub const ALL_CLIENTS: PlayerId = PlayerId(0xffff_fff7);
    /// The server.
    pub const SERVER: PlayerId = PlayerId(0xffff_fffd);
    /// The admin (`SendServerToServerAdmin*`).
    pub const ADMIN: PlayerId = PlayerId(0xffff_fff5);

    /// Guest number `n` (1-based). None for 0 and for the reserved range.
    pub const fn guest(n: u32) -> Option<PlayerId> {
        if n >= 1 && n < PLAYER_RESERVED { Some(PlayerId(n)) } else { None }
    }

    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn is_host(self) -> bool {
        self.0 == 0
    }

    pub const fn is_guest(self) -> bool {
        self.0 >= 1 && self.0 < PLAYER_RESERVED
    }

    /// One of the game's special ids (broadcast, server, admin or an unnamed neighbour).
    pub const fn is_special(self) -> bool {
        self.0 >= PLAYER_RESERVED
    }

    /// The guest's 1-based number.
    pub const fn guest_number(self) -> Option<u32> {
        if self.is_guest() { Some(self.0) } else { None }
    }
}

impl From<PlayerId> for u32 {
    fn from(id: PlayerId) -> u32 {
        id.0
    }
}

impl fmt::Debug for PlayerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            PlayerId::HOST => f.write_str("host"),
            PlayerId::ALL_CLIENTS => f.write_str("all"),
            PlayerId::SERVER => f.write_str("server"),
            PlayerId::ADMIN => f.write_str("admin"),
            PlayerId(n) => write!(f, "p{n}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_and_client_forms_round_trip() {
        for raw in [0u32, 1, 0x1d3, 0x7fff_fffe, 0x7fff_ffff] {
            let s = ServerId(raw);
            assert_eq!(s.client().0, raw | CLIENT_BIT);
            assert_eq!(s.client().server(), s);
        }
        for raw in [0x8000_0001u32, 0xffff_ffed, 0xffff_ffff] {
            let c = ClientId(raw);
            assert!(c.is_object());
            assert_eq!(c.server().client(), c);
        }
    }

    #[test]
    fn object_invalid_is_the_same_number_on_both_sides() {
        assert_eq!(ServerId::INVALID.client(), ClientId::INVALID);
        assert_eq!(ClientId::INVALID.server(), ServerId::INVALID);
        assert_eq!(ClientId::INVALID.0, ServerId::INVALID.0);
        assert!(!ServerId::INVALID.is_object() && !ClientId::INVALID.is_object());
        // 0xff000000 is not a client id, and neither is a short read's 0.
        assert!(!ClientId(0xff00_0000).is_object());
        assert!(!ClientId(0).is_object());
    }

    #[test]
    fn player_ids() {
        assert_eq!(PlayerId::guest(0), None);
        assert_eq!(PlayerId::guest(3), Some(PlayerId(3)));
        assert_eq!(PlayerId::guest(PLAYER_RESERVED), None);
        assert!(PlayerId::HOST.is_host() && !PlayerId::HOST.is_guest());
        assert!(PlayerId::ALL_CLIENTS.is_special() && PlayerId::SERVER.is_special() && PlayerId::ADMIN.is_special());
        assert_eq!(PlayerId(2).guest_number(), Some(2));
    }
}
