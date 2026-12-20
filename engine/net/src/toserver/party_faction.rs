//! Where the game dereferences null (the player without an object: every minor from 7 on calls
//! through the object's dispatch table unconditionally; a minor-7 or -8 player whose object is not a
//! creature: `GetFaction` on null; a minor-10 target that is no creature) Rust refuses the
//! message. The server info's set to 1 (`ServerInfoC8`) makes 6 and 7 only report that
//! the command is unavailable (feedback 0xc4 and 0xc5, no data); the game allocates a
//! CSWCCMessageData there and never passes it (it leaks 0x34 bytes), which nothing observes.

use super::{Ask, AskExt, Call, Decline, INVALID, MessageReader, Oid, Res, Server};

pub const FEEDBACK_UNAVAILABLE_KICK: u32 = 0xc4;
pub const FEEDBACK_UNAVAILABLE_LEAVE: u32 = 0xc5;

/// `CSWSPlayer` : the id minor 6 uses in place of the one it reads.
pub const PLAYER_KICK_ID: u32 = 0x38;
/// `CSWSCreature`, cleared by minor 7.
pub const CREATURE_52C: u32 = 0x52c;
/// `CSWSCreature` : the creature that invited this one.
pub const CREATURE_INVITER: u32 = 0x1034;
/// `CSWSCreature`, tested by minor 9.
pub const CREATURE_1038: u32 = 0x1038;

fn feedback(s: &mut impl Server, creature: Oid, kind: u32, id: Option<Oid>) -> Res<()> {
    s.act(Call::Feedback { creature, kind, ids: id.map(|i| vec![i]) })?;
    Ok(())
}

/// The player's creature (`GetGameObject`'s `AsSWSCreature`), refusing a player with no
/// object.
fn player_creature(s: &mut impl Server, player: u32) -> Res<Option<Oid>> {
    let object = s.object(Ask::PlayerObject(player))?.ok_or(Decline::Refused("a faction-party message from a player with no object (the game calls through null)"))?;
    Ok(s.yes(Ask::IsCreature(object))?.then_some(object))
}

/// A creature's faction handle; None where `GetFaction` answers null.
fn faction(s: &mut impl Server, creature: Oid) -> Res<Option<u32>> {
    s.object(Ask::Faction(creature))
}

/// The loop over a faction's members that tells each (a creature the server has) `kind` with
/// `id`: the count is read on every turn.
fn tell_members(s: &mut impl Server, faction: u32, kind: u32, id: Oid) -> Res<()> {
    let mut i = 0;
    while (i as i32) < s.ask(Ask::FactionCountOf(faction))? as i32 {
        let member = s.ask(Ask::FactionMemberOf(faction, i))?;
        if s.yes(Ask::CreatureById(member))? {
            feedback(s, member, kind, Some(id))?;
        }
        i += 1;
    }
    Ok(())
}

pub fn handle(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<()> {
    match minor {
        6 => kick(s, player, m),
        7 => leave(s, player, m),
        8 => transfer(s, player, m),
        9 => invite(s, player, m),
        0xa => decline(s, player, m),
        0xb => accept(s, player, m),
        0xc => answer(s, player, m),
        _ => Ok(()),
    }
}

fn kick(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<()> {
    m.object();
    let id = s.ask(Ask::PlayerDword(player, PLAYER_KICK_ID))?;
    let target = s.yes(Ask::CreatureById(id))?;
    if s.ask(Ask::ServerInfoC8)? == 1 {
        if target {
            feedback(s, id, FEEDBACK_UNAVAILABLE_KICK, None)?;
        }
        return Ok(());
    }
    let client = s.yes(Ask::ClientObject(id))?;
    if !target || !client {
        return Ok(());
    }
    let Some(f) = faction(s, id)? else { return Ok(()) };
    s.act(Call::FactionKick { faction: f, id })?;
    tell_members(s, f, 0x2c, id)?;
    if s.yes(Ask::CreatureById(id))? {
        feedback(s, id, 0x2d, None)?;
    }
    Ok(())
}

fn leave(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<()> {
    let id = m.object();
    let pc = player_creature(s, player)?;
    if s.ask(Ask::ServerInfoC8)? == 1 {
        let pc = pc.ok_or(Decline::Refused("a faction-party message for a player whose object is no creature (feedback on null)"))?;
        return feedback(s, pc, FEEDBACK_UNAVAILABLE_LEAVE, None);
    }
    let target = s.yes(Ask::CreatureById(id))?;
    let client = s.yes(Ask::ClientObject(id))?;
    // GetFaction on the player's creature, before any test.
    let pc = pc.ok_or(Decline::Refused("a faction-party message for a player whose object is no creature (GetFaction on null)"))?;
    let f = faction(s, pc)?;
    let Some(f) = f.filter(|_| target && client) else { return Ok(()) };
    if s.act(Call::FactionAttemptRemove { faction: f, id, by: pc })? == 1 {
        tell_members(s, f, 0x20, id)?;
        if s.yes(Ask::CreatureById(id))? {
            feedback(s, id, 0x21, None)?;
        }
    }
    if s.ask(Ask::CreatureDword(id, CREATURE_52C))? != 0 {
        s.act(Call::WriteCreature { creature: id, offset: CREATURE_52C, width: 4, value: 0 })?;
    }
    Ok(())
}

fn transfer(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<()> {
    let id = m.object();
    let target = s.yes(Ask::CreatureById(id))?;
    let pc = player_creature(s, player)?.ok_or(Decline::Refused("a leadership transfer for a player whose object is no creature (GetFaction on null)"))?;
    let f = faction(s, pc)?;
    let Some(f) = f.filter(|_| target) else { return Ok(()) };
    s.act(Call::FactionTransferLeadership { faction: f, id, by: pc })?;
    tell_members(s, f, 0x1f, id)
}

fn invite(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<()> {
    let id = m.object();
    let target = s.yes(Ask::CreatureById(id))?;
    let pc = player_creature(s, player)?;
    // The target is `id` itself as a creature: the same id names the creature in the calls.
    let (true, Some(pc)) = (target, pc) else { return Ok(()) };
    if s.ask(Ask::CreatureDword(id, CREATURE_1038))? != 0 || s.ask(Ask::CreatureDword(pc, CREATURE_1038))? != 0 {
        return feedback(s, pc, 0x22, Some(id));
    }
    if s.ask(Ask::InvitationsIgnored(id))? != 0 {
        return feedback(s, pc, 0x23, Some(id));
    }
    if s.act(Call::InvitationPending { creature: id, id: pc })? == 1 {
        return feedback(s, pc, 0x27, Some(id));
    }
    let target_faction = faction(s, id)?.ok_or(Decline::Refused("an invitation of a creature with no faction (GetSingletonParty on null)"))?;
    if s.ask(Ask::SingletonParty(target_faction))? == 0 {
        return feedback(s, pc, 0xca, Some(id));
    }
    let own = faction(s, pc)?;
    let client = s.yes(Ask::ClientObject(id))?;
    let Some(own) = own.filter(|_| client) else { return Ok(()) };
    if s.act(Call::FactionInvite { faction: own, id, by: pc })? != 1 {
        return Ok(());
    }
    feedback(s, id, 0x25, Some(pc))?;
    feedback(s, pc, 0x24, Some(id))?;
    s.act(Call::InvitationPopUp { creature: pc, target: id })?;
    Ok(())
}

fn decline(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<()> {
    let id = m.object();
    let target = s.yes(Ask::CreatureById(id))?;
    let _client = s.yes(Ask::ClientObject(id))?;
    let pc = player_creature(s, player)?.ok_or(Decline::Refused("an answer for a player whose object is no creature (the game reads null)"))?;
    if !target {
        return Err(Decline::Refused("an answer to an invitation from no creature (the game reads null)"));
    }
    if s.act(Call::ReplyToInvitation { creature: pc, answer: 2, id })? == 1 {
        feedback(s, pc, 0x28, Some(id))?;
        feedback(s, id, 0x27, Some(pc))
    } else {
        feedback(s, id, 0x2b, Some(pc))
    }
}

fn accept(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<()> {
    let Some(pc) = player_creature(s, player)? else { return Ok(()) };
    let mut id = m.object();
    if id == INVALID {
        id = s.ask(Ask::CreatureDword(pc, CREATURE_INVITER))?;
    }
    if !s.yes(Ask::CreatureById(id))? {
        return Ok(());
    }
    if s.act(Call::ReplyToInvitation { creature: pc, answer: 0, id })? == 1 {
        // The list is the one of the target's faction when it joined; the count is asked again
        // on every turn of the loop.
        let f = faction(s, id)?.ok_or(Decline::Refused("an accepted invitation to a creature with no faction (the game reads null)"))?;
        let mut i = 0;
        loop {
            let again = faction(s, id)?.ok_or(Decline::Refused("a faction that went away mid-loop"))?;
            if i as i32 >= s.ask(Ask::FactionCountOf(again))? as i32 {
                break;
            }
            let member = s.ask(Ask::FactionMemberOf(f, i))?;
            if s.yes(Ask::CreatureById(member))? {
                feedback(s, member, 0x26, Some(pc))?;
            }
            i += 1;
        }
        Ok(())
    } else {
        feedback(s, pc, 0x2b, Some(id))
    }
}

fn answer(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<()> {
    let id = m.object();
    let target = s.yes(Ask::CreatureById(id))?;
    let pc = player_creature(s, player)?;
    let client = s.yes(Ask::ClientObject(id))?;
    let (true, true, Some(pc)) = (target, client, pc) else { return Ok(()) };
    if s.act(Call::ReplyToInvitation { creature: pc, answer: 1, id })? == 1 {
        feedback(s, pc, 0x2a, Some(id))?;
        feedback(s, id, 0x29, Some(pc))
    } else {
        feedback(s, pc, 0x2b, Some(id))
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::{Fake, PC};
    use super::super::{Ask, handle as dispatch};
    use super::*;

    const T: u32 = 0x20;
    const F: u32 = 0x77;

    fn frame(minor: u8, id: u32) -> Vec<u8> {
        let mut f = vec![b'p', 0xe, minor];
        f.extend_from_slice(&id.to_le_bytes());
        f
    }

    fn fb(creature: u32, kind: u32, id: Option<u32>) -> Call {
        Call::Feedback { creature, kind, ids: id.map(|i| vec![i]) }
    }

    /// A world where faction `F` has members `members` and every id is a creature with a client.
    fn party(members: &[u32]) -> Fake {
        let mut w = Fake::permissive().with(Ask::Faction(PC), F).with(Ask::Faction(T), F).with(Ask::FactionCountOf(F), members.len() as u32).with(Ask::ClientObject(T), 1).with(Ask::ClientObject(PC), 1);
        for (i, &m) in members.iter().enumerate() {
            w = w.with(Ask::FactionMemberOf(F, i as u32), m);
        }
        w.fallback = |q| match q {
            Ask::CreatureById(_) | Ask::IsCreature(_) | Ask::PlayerExists(_) => 1,
            Ask::PlayerObject(_) => PC,
            _ => 0,
        };
        w
    }

    #[test]
    fn the_kick_uses_the_players_own_id_not_the_one_it_reads() {
        let mut w = party(&[PC, T]).with(Ask::PlayerDword(1, PLAYER_KICK_ID), T);
        let h = dispatch(&mut w, 1, &frame(6, 0x99)).unwrap();
        assert_eq!((h.ret, h.read), (None, 4));
        assert_eq!(
            w.calls,
            vec![
                Call::FactionKick { faction: F, id: T },
                fb(PC, 0x2c, Some(T)),
                fb(T, 0x2c, Some(T)),
                fb(T, 0x2d, None),
            ]
        );
    }

    #[test]
    fn with_the_server_info_set_the_kick_and_the_leave_only_report() {
        let mut w = party(&[PC, T]).with(Ask::PlayerDword(1, PLAYER_KICK_ID), T).with(Ask::ServerInfoC8, 1);
        dispatch(&mut w, 1, &frame(6, 0)).unwrap();
        assert_eq!(w.calls, vec![fb(T, 0xc4, None)]);
        let mut w = party(&[PC, T]).with(Ask::ServerInfoC8, 1);
        dispatch(&mut w, 1, &frame(7, T)).unwrap();
        assert_eq!(w.calls, vec![fb(PC, 0xc5, None)]);
        // The kick with no target creature tells nobody.
        let mut w = party(&[]).with(Ask::PlayerDword(1, PLAYER_KICK_ID), 0x55).with(Ask::ServerInfoC8, 1).with(Ask::CreatureById(0x55), 0);
        dispatch(&mut w, 1, &frame(6, 0)).unwrap();
        assert!(w.calls.is_empty());
    }

    #[test]
    fn leaving_tells_the_members_and_clears_the_targets_flag() {
        let mut w = party(&[PC, T]).returning("FactionAttemptRemove", 1).with(Ask::CreatureDword(T, CREATURE_52C), 5);
        dispatch(&mut w, 1, &frame(7, T)).unwrap();
        assert_eq!(
            w.calls,
            vec![
                Call::FactionAttemptRemove { faction: F, id: T, by: PC },
                fb(PC, 0x20, Some(T)),
                fb(T, 0x20, Some(T)),
                fb(T, 0x21, None),
                Call::WriteCreature { creature: T, offset: 0x52c, width: 4, value: 0 },
            ]
        );
        // A refused removal still clears the flag; a zero flag is left alone.
        let mut w = party(&[PC, T]).returning("FactionAttemptRemove", 0).with(Ask::CreatureDword(T, CREATURE_52C), 5);
        dispatch(&mut w, 1, &frame(7, T)).unwrap();
        assert_eq!(w.calls.len(), 2);
        let mut w = party(&[PC, T]).returning("FactionAttemptRemove", 0);
        dispatch(&mut w, 1, &frame(7, T)).unwrap();
        assert_eq!(w.calls.len(), 1);
    }

    #[test]
    fn the_leadership_goes_to_the_id_and_the_members_are_told() {
        let mut w = party(&[PC, T]);
        dispatch(&mut w, 1, &frame(8, T)).unwrap();
        assert_eq!(
            w.calls,
            vec![Call::FactionTransferLeadership { faction: F, id: T, by: PC }, fb(PC, 0x1f, Some(T)), fb(T, 0x1f, Some(T))]
        );
    }

    #[test]
    fn an_invitation_stops_at_the_first_reason() {
        let none = || party(&[PC]);
        let mut w = none().with(Ask::CreatureDword(T, CREATURE_1038), 1);
        dispatch(&mut w, 1, &frame(9, T)).unwrap();
        assert_eq!(w.calls, vec![fb(PC, 0x22, Some(T))]);
        let mut w = none().with(Ask::CreatureDword(PC, CREATURE_1038), 1);
        dispatch(&mut w, 1, &frame(9, T)).unwrap();
        assert_eq!(w.calls, vec![fb(PC, 0x22, Some(T))]);
        let mut w = none().with(Ask::InvitationsIgnored(T), 1);
        dispatch(&mut w, 1, &frame(9, T)).unwrap();
        assert_eq!(w.calls, vec![fb(PC, 0x23, Some(T))]);
        let mut w = none().returning("InvitationPending", 1);
        dispatch(&mut w, 1, &frame(9, T)).unwrap();
        assert_eq!(w.calls, vec![Call::InvitationPending { creature: T, id: PC }, fb(PC, 0x27, Some(T))]);
        let mut w = none().returning("InvitationPending", 0);
        dispatch(&mut w, 1, &frame(9, T)).unwrap();
        assert_eq!(w.calls, vec![Call::InvitationPending { creature: T, id: PC }, fb(PC, 0xca, Some(T))]);
    }

    #[test]
    fn an_invitation_that_goes_through_notifies_both_and_opens_the_pop_up() {
        let mut w = party(&[PC]).returning("InvitationPending", 0).with(Ask::SingletonParty(F), 1).returning("FactionInvite", 1);
        dispatch(&mut w, 1, &frame(9, T)).unwrap();
        assert_eq!(
            w.calls,
            vec![
                Call::InvitationPending { creature: T, id: PC },
                Call::FactionInvite { faction: F, id: T, by: PC },
                fb(T, 0x25, Some(PC)),
                fb(PC, 0x24, Some(T)),
                Call::InvitationPopUp { creature: PC, target: T },
            ]
        );
        // The faction refusing the invitation, or no client for the target: nothing more.
        let mut w = party(&[PC]).returning("InvitationPending", 0).with(Ask::SingletonParty(F), 1).returning("FactionInvite", 0);
        dispatch(&mut w, 1, &frame(9, T)).unwrap();
        assert_eq!(w.calls.len(), 2);
        let mut w = party(&[PC]).returning("InvitationPending", 0).with(Ask::SingletonParty(F), 1).with(Ask::ClientObject(T), 0);
        dispatch(&mut w, 1, &frame(9, T)).unwrap();
        assert_eq!(w.calls.len(), 1);
    }

    #[test]
    fn the_answers_to_an_invitation() {
        // 0xa: answer 2.
        let mut w = party(&[]).returning("ReplyToInvitation", 1);
        dispatch(&mut w, 1, &frame(0xa, T)).unwrap();
        assert_eq!(w.calls, vec![Call::ReplyToInvitation { creature: PC, answer: 2, id: T }, fb(PC, 0x28, Some(T)), fb(T, 0x27, Some(PC))]);
        let mut w = party(&[]).returning("ReplyToInvitation", 0);
        dispatch(&mut w, 1, &frame(0xa, T)).unwrap();
        assert_eq!(w.calls, vec![Call::ReplyToInvitation { creature: PC, answer: 2, id: T }, fb(T, 0x2b, Some(PC))]);
        // 0xc: answer 1.
        let mut w = party(&[]).returning("ReplyToInvitation", 1);
        dispatch(&mut w, 1, &frame(0xc, T)).unwrap();
        assert_eq!(w.calls, vec![Call::ReplyToInvitation { creature: PC, answer: 1, id: T }, fb(PC, 0x2a, Some(T)), fb(T, 0x29, Some(PC))]);
        let mut w = party(&[]).returning("ReplyToInvitation", 0);
        dispatch(&mut w, 1, &frame(0xc, T)).unwrap();
        assert_eq!(w.calls, vec![Call::ReplyToInvitation { creature: PC, answer: 1, id: T }, fb(PC, 0x2b, Some(T))]);
        // 0xc needs a client object for the id.
        let mut w = party(&[]).with(Ask::ClientObject(T), 0);
        dispatch(&mut w, 1, &frame(0xc, T)).unwrap();
        assert!(w.calls.is_empty());
    }

    #[test]
    fn accepting_tells_the_inviters_party_and_defaults_to_the_stored_inviter() {
        let mut w = party(&[T, PC]).returning("ReplyToInvitation", 1);
        dispatch(&mut w, 1, &frame(0xb, T)).unwrap();
        assert_eq!(
            w.calls,
            vec![Call::ReplyToInvitation { creature: PC, answer: 0, id: T }, fb(T, 0x26, Some(PC)), fb(PC, 0x26, Some(PC))]
        );
        // OBJECT_INVALID names the creature at the player's creature's.
        let mut w = party(&[T]).returning("ReplyToInvitation", 0).with(Ask::CreatureDword(PC, CREATURE_INVITER), T);
        dispatch(&mut w, 1, &frame(0xb, INVALID)).unwrap();
        assert_eq!(w.calls, vec![Call::ReplyToInvitation { creature: PC, answer: 0, id: T }, fb(PC, 0x2b, Some(T))]);
        // No creature with that id: nothing.
        let mut w = party(&[T]).with(Ask::CreatureById(0x42), 0);
        dispatch(&mut w, 1, &frame(0xb, 0x42)).unwrap();
        assert!(w.calls.is_empty());
    }

    #[test]
    fn a_player_with_no_object_is_refused_on_every_minor_from_7() {
        for minor in 7..=0xc {
            let mut w = party(&[PC]).with(Ask::PlayerObject(1), super::super::NONE);
            assert!(matches!(dispatch(&mut w, 1, &frame(minor, T)), Err(Decline::Refused(_))), "minor {minor}");
        }
    }
}
