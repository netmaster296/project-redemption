//! The player list messages, major 10: CSWSMessage::SendServerToPlayerPlayerList_All
//! _Add and the delete.
//!
//! An entry is DWORD player id, OBJID of the player's game object, STR the CNetLayer player
//! name (GetPlayerInfo(id) + 4), BOOL "has a PC", and with one: OBJID the creature, the
//! creature stats' first and last names (stats + 0x34, + 0x3c, copied: the copy's count is its
//! entries'), WORD portrait id and, for a portrait id of 0xfffe or more, the
//! 16-byte portrait resref (stats + 0x17a). The PC is the game object's creature (dispatch table +
//! 0x30) when its stats say player character; otherwise OBJECT_INVALID, which
//! GetCreatureByGameObjectID doesn't find, so BOOL 0.

use crate::loc::LocWire;
use crate::write::Writer;

pub const MAJOR: u8 = 10;
pub const ALL: u8 = 1;
pub const ADD: u8 = 2;
pub const DELETE: u8 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pc {
    pub creature: u32,
    pub first_name: LocWire,
    pub last_name: LocWire,
    pub portrait: u16,
    pub portrait_resref: [u8; 16],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub player: u32,
    pub object: u32,
    pub name: Vec<u8>,
    pub pc: Option<Pc>,
}

fn entry(w: &mut Writer, e: &Entry) {
    w.dword(e.player);
    w.object_id(e.object);
    w.exo_string(&e.name);
    w.boolean(e.pc.is_some() as u32);
    if let Some(pc) = &e.pc {
        w.object_id(pc.creature);
        w.loc(&pc.first_name);
        w.loc(&pc.last_name);
        w.word(pc.portrait);
        if pc.portrait > 0xfffd {
            w.resref(&pc.portrait_resref, 16);
        }
    }
}

/// PlayerList_All: BYTE count of the players with a game object (a char: 256 wraps to 0),
/// then their entries in player-list order. Nothing is sent when that BYTE is 0.
pub fn all(entries: &[Entry]) -> Option<Vec<u8>> {
    let mut w = Writer::new();
    let n = entries.len() as u8;
    w.byte(n);
    entries.iter().for_each(|e| entry(&mut w, e));
    (n != 0).then(|| w.finish(MAJOR, ALL))
}

/// PlayerList_Add: one entry.
pub fn add(e: &Entry) -> Vec<u8> {
    let mut w = Writer::new();
    entry(&mut w, e);
    w.finish(MAJOR, ADD)
}

/// The delete: the player id.
pub fn delete(player: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.dword(player);
    w.finish(MAJOR, DELETE)
}

/// An entry back from a frame (for tests and tools).
pub fn read_entry(r: &mut crate::write::Reader) -> Option<Entry> {
    let player = r.dword()?;
    let object = r.object_id()?;
    let name = r.exo_string()?;
    let pc = match r.dword()? {
        0 => None,
        _ => {
            let creature = r.object_id()?;
            let first_name = r.loc()?;
            let last_name = r.loc()?;
            let portrait = r.word()?;
            let mut portrait_resref = [0; 16];
            if portrait > 0xfffd {
                for b in &mut portrait_resref {
                    *b = r.byte()?;
                }
            }
            Some(Pc { creature, first_name, last_name, portrait, portrait_resref })
        }
    };
    Some(Entry { player, object, name, pc })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_players_sends_nothing() {
        assert_eq!(all(&[]), None);
        assert_eq!(delete(1), b"P\x0a\x03\x01\x00\x00\x00".to_vec());
    }
}
