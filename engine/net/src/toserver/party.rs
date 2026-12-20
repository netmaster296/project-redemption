//! The KOTOR II client sends one of its minors, 2 (the party list, the most
//! frequent message in the recorded sessions). The handler answers with
//! `SendServerToPlayerParty_List(player id, count, list, 1, leader)`: the player's creature's
//! faction (`CSWSCreature::GetFaction`, its member list +0 and count +4) and the creature's id
//! `(player id, 0, 0, 1, OBJECT_INVALID)` for a player without an object. A creature without a
//! faction (the blank creature a player gets without a party member of its own) is dereferenced
//! by the game: that crashed the co-op host (7385e79, where net.rs refuses such a join); the standalone flow
//! refuses the message instead.

use super::party_faction;
use super::{Ask, AskExt, Call, Decline, MessageReader, Res, Server};

pub fn handle(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<Option<u32>> {
    if m.overflowed() {
        return Ok(Some(0));
    }
    match minor {
        0x02 => {
            match s.object(Ask::PlayerObject(player))? {
                None => {
                    s.act(Call::PartyList { player, creature: None })?;
                }
                Some(o) => {
                    // AsSWSCreature and GetFaction are dereferenced untested.
                    if !s.yes(Ask::IsCreature(o))? || !s.yes(Ask::HasStats(o))? || s.ask(Ask::FactionCount(o))? == super::NONE {
                        return Err(Decline::Refused("the party list for a player whose object has no faction (the game dereferences null)"));
                    }
                    s.act(Call::PartyList { player, creature: Some(o) })?;
                }
            }
            Ok(Some(1))
        }
        0x06..=0x0c => {
            party_faction::handle(s, player, minor, m)?;
            Ok(None)
        }
        _ => Ok(Some(0)),
    }
}
