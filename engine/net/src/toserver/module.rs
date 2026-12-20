//! The client says its module is ready (2), saves (4) or loads (5) a game, or leaves (7). The
//! handler tests the overflow once before the minor and then, on 4, 5 and 7, only whether
//! bytes are left; a short 4 or 5 reads zeros and empty strings without ending.
//!
//! - 2 (967 times in the recorded sessions): when the player's load state is 1 and the
//! server's mode is 2, `player = 1`, `InitiateModuleForPlayer(player)` and the player
//! lists (`PlayerList_Add(PLAYERID_ALL, player)`, `PlayerList_All(player)`); the answer is
//! the AND of the two lists' answers, 1 when nothing ran.
//! - 4 (a save, 54 recorded): a DWORD id, two strings (the second becomes the server's save
//! name through, which the game does before testing anything else); with
//! bytes left or no character on the player the answer is 0, else
//! `SaveGame(id, first, player, 0)`'s.
//! - 7: bytes left 0, else and 1.
//! - any other minor: 0.

use super::{Ask, Call, MessageReader, Res, Server};

/// `CSWSPlayer`, set before the module is initiated.
pub const PLAYER_7C: u32 = 0x7c;
pub const PLAYER_CHARACTER: u32 = 0x3c;

pub fn handle(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() {
        return Ok(0);
    }
    match minor {
        2 => {
            let mut ret = 1;
            if s.ask(Ask::PlayerLoadState(player))? == 1 && s.ask(Ask::ServerMode)? as u16 as i16 == 2 {
                s.act(Call::WritePlayerDword { player, offset: PLAYER_7C, value: 1 })?;
                s.act(Call::InitiateModuleForPlayer { player })?;
                ret &= s.act(Call::PlayerListAdd { player })?;
                ret &= s.act(Call::PlayerListAll { player })?;
            }
            Ok(ret)
        }
        4 => {
            let id = m.dword();
            let first = m.exo_string();
            let second = m.exo_string();
            s.act(Call::SetSaveName { text: second })?;
            if m.left() || s.ask(Ask::PlayerDword(player, PLAYER_CHARACTER))? == 0 {
                return Ok(0);
            }
            s.act(Call::SaveGame { id, name: first, player })
        }
        5 => {
            let id = m.dword();
            let first = m.exo_string();
            let second = m.exo_string();
            if m.left() || s.ask(Ask::PlayerDword(player, PLAYER_CHARACTER))? == 0 {
                return Ok(0);
            }
            if s.ask(Ask::SaveBusy)? == 1 {
                return Ok(0);
            }
            s.act(Call::SetSaveBusy { value: 1 })?;
            s.act(Call::ModuleLoadStart { player })?;
            s.act(Call::LoadGame { id, first, second, player })
        }
        7 => {
            if m.left() {
                return Ok(0);
            }
            s.act(Call::ModuleKick)?;
            Ok(1)
        }
        _ => Ok(0),
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::Fake;
    use super::super::handle as dispatch;
    use super::*;

    fn frame(minor: u8, body: &[u8]) -> Vec<u8> {
        let mut f = vec![b'p', 3, minor];
        f.extend_from_slice(body);
        f
    }

    fn string(out: &mut Vec<u8>, s: &str) {
        out.extend_from_slice(&(s.len() as u32).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }

    /// 7003040000000009000000515549434b5341564509000000515549434b53415645, a recorded save.
    #[test]
    fn a_recorded_save_names_the_game_and_saves() {
        let f: Vec<u8> = (0..66).step_by(2).map(|i| u8::from_str_radix(&"7003040000000009000000515549434b5341564509000000515549434b53415645"[i..i + 2], 16).unwrap()).collect();
        let mut w = Fake::permissive().with(Ask::PlayerDword(1, PLAYER_CHARACTER), 0x1234);
        let h = dispatch(&mut w, 1, &f).unwrap();
        assert_eq!((h.ret, h.read as usize), (Some(1), f.len() - 3));
        assert_eq!(
            w.calls,
            vec![Call::SetSaveName { text: b"QUICKSAVE".to_vec() }, Call::SaveGame { id: 0, name: b"QUICKSAVE".to_vec(), player: 1 }]
        );
    }

    #[test]
    fn a_save_without_a_character_still_names_the_game() {
        let mut body = 7u32.to_le_bytes().to_vec();
        string(&mut body, "a");
        string(&mut body, "b");
        let mut w = Fake::permissive();
        assert_eq!(dispatch(&mut w, 1, &frame(4, &body)).unwrap().ret, Some(0));
        assert_eq!(w.calls, vec![Call::SetSaveName { text: b"b".to_vec() }]);
        // A short message reads zeros and empty strings and goes on to the save (no overflow test).
        let mut w = Fake::permissive().with(Ask::PlayerDword(1, PLAYER_CHARACTER), 1);
        assert_eq!(dispatch(&mut w, 1, &frame(4, &[])).unwrap().ret, Some(1));
        assert_eq!(w.calls[1], Call::SaveGame { id: 0, name: vec![], player: 1 });
        // Bytes left: nothing after the name.
        let mut long = body.clone();
        long.push(0);
        let mut w = Fake::permissive().with(Ask::PlayerDword(1, PLAYER_CHARACTER), 1);
        assert_eq!(dispatch(&mut w, 1, &frame(4, &long)).unwrap().ret, Some(0));
        assert_eq!(w.calls.len(), 1);
    }

    /// 700305000000000900000071756963 6b736176650600000030303145424f, a recorded load.
    #[test]
    fn a_recorded_load_sets_the_flag_tells_the_player_and_loads() {
        let hex = "7003050000000009000000717569636b736176650600000030303145424f";
        let f: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        let mut w = Fake::permissive().with(Ask::PlayerDword(1, PLAYER_CHARACTER), 1);
        let h = dispatch(&mut w, 1, &f).unwrap();
        assert_eq!((h.ret, h.read as usize), (Some(1), f.len() - 3));
        assert_eq!(
            w.calls,
            vec![
                Call::SetSaveBusy { value: 1 },
                Call::ModuleLoadStart { player: 1 },
                Call::LoadGame { id: 0, first: b"quicksave".to_vec(), second: b"001EBO".to_vec(), player: 1 },
            ]
        );
        // A load under way is refused with nothing done.
        let mut w = Fake::permissive().with(Ask::PlayerDword(1, PLAYER_CHARACTER), 1).with(Ask::SaveBusy, 1);
        assert_eq!(dispatch(&mut w, 1, &f).unwrap().ret, Some(0));
        assert!(w.calls.is_empty());
        // No character: nothing either.
        let mut w = Fake::permissive();
        assert_eq!(dispatch(&mut w, 1, &f).unwrap().ret, Some(0));
        assert!(w.calls.is_empty());
    }

    #[test]
    fn the_module_is_ready_only_for_a_loading_player_on_a_running_server() {
        let mut w = Fake::permissive().with(Ask::PlayerLoadState(1), 1).with(Ask::ServerMode, 2);
        assert_eq!(dispatch(&mut w, 1, &frame(2, &[])).unwrap().ret, Some(1));
        assert_eq!(
            w.calls,
            vec![
                Call::WritePlayerDword { player: 1, offset: 0x7c, value: 1 },
                Call::InitiateModuleForPlayer { player: 1 },
                Call::PlayerListAdd { player: 1 },
                Call::PlayerListAll { player: 1 },
            ]
        );
        // The answer is the AND of the lists'.
        let mut w = Fake::permissive().with(Ask::PlayerLoadState(1), 1).with(Ask::ServerMode, 2).returning("PlayerListAll", 0);
        assert_eq!(dispatch(&mut w, 1, &frame(2, &[])).unwrap().ret, Some(0));
        // Any other state or mode: 1, nothing done.
        for (state, mode) in [(0, 2), (1, 1), (2, 2)] {
            let mut w = Fake::permissive().with(Ask::PlayerLoadState(1), state).with(Ask::ServerMode, mode);
            assert_eq!(dispatch(&mut w, 1, &frame(2, &[])).unwrap().ret, Some(1));
            assert!(w.calls.is_empty());
        }
    }

    #[test]
    fn minor_7_and_the_rest() {
        let mut w = Fake::permissive();
        assert_eq!(dispatch(&mut w, 1, &frame(7, &[])).unwrap().ret, Some(1));
        assert_eq!(w.calls, vec![Call::ModuleKick]);
        assert_eq!(dispatch(&mut Fake::permissive(), 1, &frame(7, &[1])).unwrap().ret, Some(0));
        assert_eq!(dispatch(&mut Fake::permissive(), 1, &frame(3, &[])).unwrap().ret, Some(0));
    }
}
