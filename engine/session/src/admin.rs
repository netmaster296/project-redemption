//! tsl-session/src/admin.rs
//!
//! The server-admin status message the engine sends while it accepts a player: what
//! `CServerExoAppInternal::PlayerListChange` does after `HandleBNCSMessage` calls it.
//!
//! The text, with `\n` between the lines and no newline at the end:
//!
//! text
//! ServerStatus.PlayerList ServerAdmins: <count>
//! <name> [ServerAdmin] (one line per admin, newest first)
//! Players: <count>
//! <name> [Player] (one line per player, newest first)
//! Total: <admins + players>
//!
//! A name is `GetPlayerInfo(id).name` read when the message is built, so it is the layer's one
//! shared PlayerInfo (the name the BNCS just stored) unless the runtime hook on `GetPlayerInfo`
//! answers a guest's own record ([`PlayerNames`]). The "Bad StrRef" in the recorded sessions is
//! the name the client sent: the string table's answer for a missing entry, put into the BNCS by
//! the client's own code; nothing here looks it up.

use tsl_net::ids::PlayerId;

use crate::netlayer::PlayerInfo;
use crate::owner::{Outbound, Owner};

/// The id the admin channel is sent to.
pub const ADMIN_CHANNEL: PlayerId = PlayerId::ADMIN;
/// The text the status message starts with (`Format("%s.%s ", "ServerStatus", "PlayerList")`).
pub const PLAYER_LIST_HEAD: &str = "ServerStatus.PlayerList ";

/// `GetPlayerInfo(player).name`, from outside the model: the game's function is hooked by the runtime
/// on a host (a guest has its own record), so the model asks instead of assuming one name.
pub trait PlayerNames {
    /// The name `GetPlayerInfo(player)` holds right now. `shared` is the layer's own record
    fn name_of(&self, player: u32, shared: &PlayerInfo) -> Vec<u8>;
}

/// Every id answers the layer's one PlayerInfo.
pub struct SharedInfo;

impl PlayerNames for SharedInfo {
    fn name_of(&self, _player: u32, shared: &PlayerInfo) -> Vec<u8> {
        shared.name.clone()
    }
}

/// The server's two lists, as player ids, head (newest) first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Roster {
    /// CServerExoAppInternal + 0x10068 (CSWSSysAdmin, id at +4).
    pub admins: Vec<u32>,
    /// CServerExoAppInternal + 0x10064 (CSWSPlayer, id at +4).
    pub players: Vec<u32>,
}

impl Roster {
    /// `PlayerListChange(player, 1, ..)`'s list part: the flags decide which list takes the id.
    pub fn join(&mut self, player: u32, info: &PlayerInfo) {
        if info.admin == 1 {
            self.admins.insert(0, player);
        }
        if info.player == 1 {
            self.players.insert(0, player);
        }
    }

    /// `PlayerListChange(player, 0, ..)`'s list part: the first entry with this id leaves each
    /// list the flags name.
    pub fn leave(&mut self, player: u32, info: &PlayerInfo) {
        if info.admin == 1 {
            remove_first(&mut self.admins, player);
        }
        if info.player == 1 {
            remove_first(&mut self.players, player);
        }
    }

    /// `GetPlayerListString`: the text after "ServerStatus.PlayerList ".
    pub fn list_string(&self, shared: &PlayerInfo, names: &dyn PlayerNames) -> Vec<u8> {
        let mut out = format!("ServerAdmins: {}", self.admins.len()).into_bytes();
        for &id in &self.admins {
            out.push(b'\n');
            out.extend_from_slice(&c_text(names.name_of(id, shared)));
            out.extend_from_slice(b" [ServerAdmin]");
        }
        out.push(b'\n');
        out.extend_from_slice(format!("Players: {}", self.players.len()).as_bytes());
        for &id in &self.players {
            out.push(b'\n');
            out.extend_from_slice(&c_text(names.name_of(id, shared)));
            out.extend_from_slice(b" [Player]");
        }
        out.push(b'\n');
        out.extend_from_slice(format!("Total: {}", self.admins.len() + self.players.len()).as_bytes());
        out
    }

    /// The whole frame `SendServerToServerAdminPlayerList` sends.
    pub fn player_list_frame(&self, shared: &PlayerInfo, names: &dyn PlayerNames) -> Vec<u8> {
        let mut text = PLAYER_LIST_HEAD.as_bytes().to_vec();
        text.extend_from_slice(&self.list_string(shared, names));
        admin_frame(&text)
    }
}

fn remove_first(list: &mut Vec<u32>, player: u32) {
    if let Some(at) = list.iter().position(|&p| p == player) {
        list.remove(at);
    }
}

/// A CExoString's `CStr` as `strlen` and the append see it: up to the first NUL.
fn c_text(name: Vec<u8>) -> Vec<u8> {
    name.into_iter().take_while(|&b| b != 0).collect()
}

/// `SendServerToServerAdminMessage`: 'S', the text's `strlen` bytes, no NUL.
pub fn admin_frame(text: &[u8]) -> Vec<u8> {
    let mut frame = vec![b'S'];
    frame.extend(text.iter().copied().take_while(|&b| b != 0));
    frame
}

/// The server's owner, as far as the handshake goes: keeps the two lists and sends the admin
/// status message on every join. HandleMessage and whatever else a join or a leave does in the
/// exe are not modelled and do nothing.
pub struct ServerOwner<N: PlayerNames = SharedInfo> {
    pub roster: Roster,
    pub names: N,
}

impl ServerOwner<SharedInfo> {
    pub fn new() -> Self {
        ServerOwner { roster: Roster::default(), names: SharedInfo }
    }
}

impl Default for ServerOwner<SharedInfo> {
    fn default() -> Self {
        Self::new()
    }
}

impl<N: PlayerNames> Owner for ServerOwner<N> {
    fn player_list_change(&mut self, out: &mut dyn Outbound, player: PlayerId, joined: bool, _flags: u32) -> u32 {
        // The layer's one PlayerInfo, whichever player is meant.
        let Some(info) = out.player_info(player) else { return 0 };
        if joined {
            self.roster.join(player.0, &info);
            let frame = self.roster.player_list_frame(&info, &self.names);
            let _ = out.send(ADMIN_CHANNEL, frame);
        } else {
            self.roster.leave(player.0, &info);
        }
        0
    }

    fn handle_message(&mut self, _: &mut dyn Outbound, _: PlayerId, _: &[u8], _: u32) -> u32 {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::netlayer::{LayerId, LayerOutbound, Mode, Net};

    const HOST_105: &str = "535365727665725374617475732e506c617965724c6973742053657276657241646d696e733a20310a42616420537472526566205b53657276657241646d696e5d0a506c61796572733a20310a42616420537472526566205b506c617965725d0a546f74616c3a2032";
    /// The 123 bytes sent when the first guest joined (same session, 129085 ms).
    const GUEST_123: &str = "535365727665725374617475732e506c617965724c6973742053657276657241646d696e733a20310a42616420537472526566205b53657276657241646d696e5d0a506c61796572733a20320a506c617965722031205b506c617965725d0a42616420537472526566205b506c617965725d0a546f74616c3a2033";

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
    }

    fn bad_strref() -> PlayerInfo {
        PlayerInfo { connected: 1, name: b"Bad StrRef".to_vec(), player: 1, game_master: 0, admin: 1 }
    }

    #[test]
    fn host_connection_matches_the_recorded_105_bytes() {
        let info = bad_strref();
        let mut roster = Roster::default();
        roster.join(0, &info);
        let frame = roster.player_list_frame(&info, &SharedInfo);
        assert_eq!(frame, unhex(HOST_105));
        assert_eq!(frame.len(), 105);
        assert_eq!(frame[0], b'S');
        assert_ne!(*frame.last().unwrap(), 0);
        assert_eq!(
            String::from_utf8(frame[1..].to_vec()).unwrap(),
            "SServerStatus.PlayerList ServerAdmins: 1\nBad StrRef [ServerAdmin]\nPlayers: 1\nBad StrRef [Player]\nTotal: 2"[1..]
        );
    }

    /// Names per id, as the runtime GetPlayerInfo hook answers on a host.
    struct Guests;
    impl PlayerNames for Guests {
        fn name_of(&self, player: u32, shared: &PlayerInfo) -> Vec<u8> {
            if player == 1 { b"Player 1".to_vec() } else { shared.name.clone() }
        }
    }

    #[test]
    fn a_guest_joining_the_host_matches_the_recorded_123_bytes() {
        // The host is in both lists; guest 1 (a player, not an admin) joins and goes to the head.
        let mut roster = Roster::default();
        roster.join(0, &bad_strref());
        let guest = PlayerInfo { connected: 1, name: b"Player 1".to_vec(), player: 1, game_master: 0, admin: 0 };
        roster.join(1, &guest);
        assert_eq!(roster.admins, [0]);
        assert_eq!(roster.players, [1, 0]);
        let frame = roster.player_list_frame(&bad_strref(), &Guests);
        assert_eq!(frame, unhex(GUEST_123));
        assert_eq!(frame.len(), 123);
    }

    fn pair() -> (Net, LayerId) {
        let mut net = Net::new(Mode::ExeCompatible);
        net.trace = true;
        let (server, client) = (net.add_layer(), net.add_layer());
        net.initialize(server, 1);
        net.initialize(client, 2);
        net.layers[server].start_server_mode(b"s");
        (net, server)
    }

    #[test]
    fn leaving_removes_and_sends_nothing() {
        let (mut net, server) = pair();
        net.layers[server].player_info = bad_strref();
        let mut owner = ServerOwner::new();
        owner.player_list_change(&mut LayerOutbound::new(&mut net, server), PlayerId::HOST, true, 0);
        assert_eq!(net.sent.len(), 1);
        owner.player_list_change(&mut LayerOutbound::new(&mut net, server), PlayerId::HOST, false, 0);
        assert_eq!(net.sent.len(), 1);
        assert_eq!(owner.roster, Roster::default());
    }

    #[test]
    fn a_player_with_neither_flag_still_gets_a_message() {
        let info = PlayerInfo { connected: 1, name: b"x".to_vec(), ..PlayerInfo::default() };
        let roster = Roster::default();
        assert_eq!(roster.list_string(&info, &SharedInfo), b"ServerAdmins: 0\nPlayers: 0\nTotal: 0".to_vec());
    }

    #[test]
    fn names_stop_at_a_nul() {
        let info = PlayerInfo { name: b"ab\0cd".to_vec(), player: 1, ..PlayerInfo::default() };
        let mut roster = Roster::default();
        roster.join(7, &info);
        assert_eq!(roster.list_string(&info, &SharedInfo), b"ServerAdmins: 0\nPlayers: 1\nab [Player]\nTotal: 1".to_vec());
    }

    #[test]
    fn the_bncs_handshake_sends_the_status_then_the_bncr() {
        let (mut net, server) = pair();
        let bncs = unhex("424e4353550000100a42616420537472526566");
        assert_eq!(bncs.len(), 19);
        let mut owner = ServerOwner::new();
        assert!(net.handle_bncs_message(server, &mut owner, PlayerId::HOST, &bncs));
        let sent: Vec<&Vec<u8>> = net.sent.iter().map(|s| &s.frame).collect();
        assert_eq!(sent, [&unhex(HOST_105), &unhex("424e4352414310550000")]);
    }
}
