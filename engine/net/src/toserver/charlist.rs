//! **CharList.** Minor 1 asks for the list of characters: with nothing left in the message
//! a server running a module (mode 1 or 2) answers with (the list of
//! .bic files, 0x11/2; the writer is [`crate::charlist::send_char_list`]); in any other mode
//! (the request goes to the internal, which keeps the player waiting).
//! Minor 3 asks to download one: a BYTE kind and a 16-byte resref, then, with nothing left
//! (the writer is [`crate::charlist::send_char_download`]).
//! The handler returns nothing (the answer is `None`); it tests the overflow once, before the
//! minor, and 1 and 3 test bytes left.
//!
//! **PlayModuleCharacterList.** The client says its character list screen is closing (1
//! Stop) or opening (2, Start). Both answer 0 on overflow or bytes left. Start sets the
//! player's to 0. Stop first tells every player in the server's list that has an object
//! (and an object id other than OBJECT_INVALID, and a message layer) about this player's
//! character (itself included)
//! then sets to 1. Both answer 1.

use super::{Ask, Call, MessageReader, NONE, Res, Server};

/// `CSWSPlayer` : the character list screen is open (0) or closed (1).
pub const PLAYER_LIST_FLAG: u32 = 0x48;

pub fn handle(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<Option<u32>> {
    if m.overflowed() {
        return Ok(None);
    }
    match minor {
        1 => {
            if m.left() {
                return Ok(None);
            }
            let mode = s.ask(Ask::ServerMode)? as u16 as i16;
            if mode == 1 || mode == 2 {
                s.act(Call::SendCharList { player })?;
            } else {
                s.act(Call::CharListRequest { player })?;
            }
        }
        3 => {
            let kind = m.byte();
            let resref = m.resref(0x10);
            if m.left() {
                return Ok(None);
            }
            s.act(Call::SendCharDownload { player, kind, resref })?;
        }
        _ => {}
    }
    Ok(None)
}

/// Major 0x31: 1 stop, 2 start.
pub fn play_module_list(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() {
        return Ok(0);
    }
    match minor {
        1 => {
            if m.overflowed() || m.left() {
                return Ok(0);
            }
            let len = s.ask(Ask::PlayerListLen)?;
            for i in 0..len {
                let object = s.ask(Ask::PlayerListObject(i))?;
                if object != NONE {
                    s.act(Call::PlayModuleCharacterEntry { to: player, object })?;
                }
            }
            s.act(Call::WritePlayerDword { player, offset: PLAYER_LIST_FLAG, value: 1 })?;
            Ok(1)
        }
        2 => {
            if m.overflowed() || m.left() {
                return Ok(0);
            }
            s.act(Call::WritePlayerDword { player, offset: PLAYER_LIST_FLAG, value: 0 })?;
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

    fn frame(major: u8, minor: u8, body: &[u8]) -> Vec<u8> {
        let mut f = vec![b'p', major, minor];
        f.extend_from_slice(body);
        f
    }

    #[test]
    fn the_list_request_depends_on_the_server_mode() {
        for mode in [1, 2] {
            let mut w = Fake::permissive().with(Ask::ServerMode, mode);
            let h = dispatch(&mut w, 4, &frame(0x11, 1, &[])).unwrap();
            assert_eq!((h.ret, h.read), (None, 0));
            assert_eq!(w.calls, vec![Call::SendCharList { player: 4 }]);
        }
        for mode in [0, 3, 0x10000, 0xffff] {
            let mut w = Fake::permissive().with(Ask::ServerMode, mode);
            dispatch(&mut w, 4, &frame(0x11, 1, &[])).unwrap();
            assert_eq!(w.calls, vec![Call::CharListRequest { player: 4 }]);
        }
        // Bytes left: nothing.
        let mut w = Fake::permissive().with(Ask::ServerMode, 1);
        dispatch(&mut w, 4, &frame(0x11, 1, &[0])).unwrap();
        assert!(w.calls.is_empty());
    }

    #[test]
    fn a_download_request_reads_the_kind_and_the_resref() {
        let mut body = vec![4u8];
        let mut name = b"player".to_vec();
        name.resize(16, 0);
        body.extend_from_slice(&name);
        let mut w = Fake::permissive();
        let h = dispatch(&mut w, 4, &frame(0x11, 3, &body)).unwrap();
        assert_eq!(h.read, 17);
        let mut resref = [0u8; 16];
        resref[..6].copy_from_slice(b"player");
        assert_eq!(w.calls, vec![Call::SendCharDownload { player: 4, kind: 4, resref }]);
        // A short message reads zeros and still asks (only bytes left is tested).
        let mut w = Fake::permissive();
        dispatch(&mut w, 4, &frame(0x11, 3, &[])).unwrap();
        assert_eq!(w.calls, vec![Call::SendCharDownload { player: 4, kind: 0, resref: [0; 16] }]);
        let mut long = body.clone();
        long.push(0);
        let mut w = Fake::permissive();
        dispatch(&mut w, 4, &frame(0x11, 3, &long)).unwrap();
        assert!(w.calls.is_empty());
    }

    #[test]
    fn closing_the_list_screen_sends_the_character_to_every_player_with_an_object() {
        let mut w = Fake::permissive().with(Ask::PlayerListLen, 3).with(Ask::PlayerListObject(0), 0x10).with(Ask::PlayerListObject(1), NONE).with(Ask::PlayerListObject(2), 0x11);
        let h = dispatch(&mut w, 4, &frame(0x31, 1, &[])).unwrap();
        assert_eq!(h.ret, Some(1));
        assert_eq!(
            w.calls,
            vec![
                Call::PlayModuleCharacterEntry { to: 4, object: 0x10 },
                Call::PlayModuleCharacterEntry { to: 4, object: 0x11 },
                Call::WritePlayerDword { player: 4, offset: 0x48, value: 1 },
            ]
        );
        let mut w = Fake::permissive();
        assert_eq!(dispatch(&mut w, 4, &frame(0x31, 2, &[])).unwrap().ret, Some(1));
        assert_eq!(w.calls, vec![Call::WritePlayerDword { player: 4, offset: 0x48, value: 0 }]);
        // Bytes left, or another minor: 0.
        for (minor, body) in [(1u8, &[0u8][..]), (2, &[0][..]), (3, &[][..])] {
            let mut w = Fake::permissive();
            assert_eq!(dispatch(&mut w, 4, &frame(0x31, minor, body)).unwrap().ret, Some(0));
            assert!(w.calls.is_empty());
        }
    }
}
