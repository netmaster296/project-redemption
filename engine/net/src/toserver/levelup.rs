//! The level-up message, major 0x1d minor 0:
//! the client's writer (old and new client stats: what changed) and the reads of
//! `CSWSMessage::HandlePlayerToServerLevelUpMessage`. What the server does with it
//! is tsl-rules' `levelup`; [`handle`] is the handler over
//! [`Server`]: the reads, then one [`Call::LevelUp`] that stands for everything after them.
//!
//! The body, in order:
//! - BYTE the class (the new stats' last class)
//! - BYTE the ability raised, only when the new level is a multiple of 4 (the reader asks
//! (GetLevel(0) + 1) % 4 on the server's stats; the writer % 4 on the new
//! client stats): the first base score the new
//! stats have above the old
//! - DWORD a mask of the skills whose rank changed (bit per skill of the rules), then for each
//! set bit a BYTE: new rank minus old (signed)
//! - WORD the skill points left
//! - BYTE new feat count minus old, then a WORD for each of the new stats' feats the old
//! stats don't have
//! - BYTE a count and a DWORD per power the new stats know in their last class slot and the
//! old don't (the same slot index), then the same for the powers the old know and the new
//! don't.

use super::{Ask, AskExt, Call, Decline, MessageReader, Res, Server};
use crate::write::Writer;

/// The major of the message.
pub const MAJOR: u8 = 0x1d;

/// The message's content.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct LevelUp {
    pub class: u8,
    pub ability: Option<u8>,
    /// Each skill the mask names and its change, in skill order.
    pub skills: Vec<(u8, i8)>,
    pub skill_points: u16,
    pub feats: Vec<u16>,
    pub known: Vec<i32>,
    pub removed: Vec<i32>,
}

pub fn handle(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() || minor != 0 {
        return Ok(0);
    }
    let object = s.object(Ask::PlayerObject(player))?.ok_or(Decline::Refused("a level up from a player with no object (the game calls through null)"))?;
    if !s.yes(Ask::IsCreature(object))? {
        return Ok(0);
    }
    let level = s.ask(Ask::CreatureLevel(object))? as u8;
    let skills = s.ask(Ask::SkillCount)? as u8;
    let Some(message) = read(m, level, skills) else { return Ok(0) };
    s.act(Call::LevelUp { player, creature: object, message })
}

/// HandlePlayerToServerLevelUpMessage's reads (after its first overflow check and the minor's):
/// `level` is the creature's GetLevel(0) before the level up, `skill_count` the rules'. None
/// when the reads overflowed or left bytes ( / : the handler then
/// frees the record and answers 0).
pub fn read(m: &mut MessageReader, level: u8, skill_count: u8) -> Option<LevelUp> {
    let mut out = LevelUp { class: m.byte(), ..LevelUp::default() };
    if (level as u32 + 1).is_multiple_of(4) {
        out.ability = Some(m.byte());
    }
    let mask = m.dword();
    for i in 0..skill_count {
        if mask & 1u32.wrapping_shl(i as u32 & 0x1f) != 0 {
            out.skills.push((i, m.byte() as i8));
        }
    }
    out.skill_points = m.word();
    let feats = m.byte();
    for _ in 0..feats {
        out.feats.push(m.word());
    }
    let known = m.byte();
    for _ in 0..known {
        out.known.push(m.dword() as i32);
    }
    let removed = m.byte();
    for _ in 0..removed {
        out.removed.push(m.dword() as i32);
    }
    (!m.overflowed() && !m.left()).then_some(out)
}

/// body for a level up whose content the client worked out: `new_level` is the
/// new stats' level, `skill_count` the rules', `feat_delta` the new feat count
/// less the old (the BYTE written; the feats themselves are `m.feats`).
pub fn write(m: &LevelUp, new_level: u8, skill_count: u8, feat_delta: u8) -> Vec<u8> {
    let mut w = Writer::new();
    w.byte(m.class);
    if new_level.is_multiple_of(4) {
        // The writer's chain writes nothing when no score went up.
        if let Some(a) = m.ability {
            w.byte(a);
        }
    }
    let mut mask = 0u32;
    for &(skill, _) in &m.skills {
        if skill < skill_count {
            mask |= 1u32.wrapping_shl(skill as u32 & 0x1f);
        }
    }
    w.dword(mask);
    for &(skill, change) in &m.skills {
        if skill < skill_count {
            w.byte(change as u8);
        }
    }
    w.word(m.skill_points);
    w.byte(feat_delta);
    for &f in &m.feats {
        w.word(f);
    }
    w.byte(m.known.len() as u8);
    for &s in &m.known {
        w.dword(s as u32);
    }
    w.byte(m.removed.len() as u8);
    for &s in &m.removed {
        w.dword(s as u32);
    }
    let mut frame = w.finish(MAJOR, 0);
    frame[0] = super::PLAYER_TO_SERVER;
    frame
}

/// The client creature stats fields reads from the old and new `CSWCCreatureStats`
/// blocks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientLevelUpStats {
    /// : number of classes.
    pub num_classes: u8,
    pub classes: [(u8, u8); 2],
    pub abilities: [u8; 6],
    /// : skill ranks array (signed bytes, length >= skill_count).
    pub skills: Vec<i8>,
    /// : unspent skill points.
    pub skill_points: u16,
    pub feats: Vec<u16>,
    pub bonus_feats: Vec<u16>,
    pub known_spells: [Vec<i32>; 2],
}

/// whole: diffs two `CSWCCreatureStats` snapshots and builds the 0x1d/0 frame.
pub fn write_from_stats(old: &ClientLevelUpStats, new: &ClientLevelUpStats, skill_count: u8) -> Vec<u8> {
    let slot = new.num_classes.wrapping_sub(1);
    let class = if slot < 2 { new.classes[slot as usize].0 } else { 0xff };
    let mut new_level = 0u32;
    for i in 0..new.num_classes {
        if i < 2 {
            new_level = new_level.wrapping_add(u32::from(new.classes[i as usize].1));
        }
    }
    let new_level = new_level as u8;
    let ability = if new_level.is_multiple_of(4) {
        (0..6u8).find(|&i| new.abilities[i as usize] > old.abilities[i as usize])
    } else {
        None
    };
    let mut mask = 0u32;
    for i in 0..skill_count {
        let nr = new.skills.get(i as usize).copied().unwrap_or(0);
        let or = old.skills.get(i as usize).copied().unwrap_or(0);
        if nr != or {
            mask |= 1u32.wrapping_shl(u32::from(i) & 0x1f);
        }
    }
    let mut skills = Vec::new();
    for i in 0..skill_count {
        if mask & 1u32.wrapping_shl(u32::from(i) & 0x1f) != 0 {
            let nr = new.skills.get(i as usize).copied().unwrap_or(0);
            let or = old.skills.get(i as usize).copied().unwrap_or(0);
            skills.push((i, nr.wrapping_sub(or)));
        }
    }
    let feat_delta = (new.feats.len() as u16).wrapping_sub(old.feats.len() as u16) as u8;
    let feats: Vec<u16> = new
        .feats
        .iter()
        .copied()
        .filter(|&f| f == 0xffff || (!old.feats.contains(&f) && !old.bonus_feats.contains(&f)))
        .collect();
    let (known, removed) = if slot < 2 {
        let ns = &new.known_spells[slot as usize];
        let os = &old.known_spells[slot as usize];
        let added = ns.iter().copied().filter(|s| !os.contains(s)).collect();
        let gone = os.iter().copied().filter(|s| !ns.contains(s)).collect();
        (added, gone)
    } else {
        (Vec::new(), Vec::new())
    };
    let m = LevelUp { class, ability, skills, skill_points: new.skill_points, feats, known, removed };
    write(&m, new_level, skill_count, feat_delta)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_up_reads_back_as_written() {
        let m = LevelUp { class: 4, ability: Some(4), skills: vec![(1, 2), (6, 1)], skill_points: 3, feats: vec![0x8, 0x5d], known: vec![0x14], removed: vec![] };
        let frame = write(&m, 24, 8, 2);
        assert_eq!(&frame[1..3], &[MAJOR, 0]);
        let mut r = MessageReader::new(&frame[3..]);
        assert_eq!(read(&mut r, 23, 8), Some(m.clone()));
        // A level that isn't a multiple of 4 carries no ability.
        let plain = LevelUp { ability: None, ..m };
        let frame = write(&plain, 25, 8, 2);
        let mut r = MessageReader::new(&frame[3..]);
        assert_eq!(read(&mut r, 24, 8), Some(plain));
    }

    #[test]
    fn a_short_or_long_body_is_refused() {
        let m = LevelUp { class: 4, ..LevelUp::default() };
        let frame = write(&m, 2, 8, 0);
        let body = &frame[3..];
        assert_eq!(read(&mut MessageReader::new(&body[..body.len() - 1]), 1, 8), None);
        let mut long = body.to_vec();
        long.push(0);
        assert_eq!(read(&mut MessageReader::new(&long), 1, 8), None);
    }

    #[test]
    fn the_handler_reads_the_message_and_hands_the_record_to_the_level_up() {
        use super::super::fake::{Fake, PC};
        use super::super::{Call, handle as dispatch};
        let m = LevelUp { class: 4, ability: Some(4), skills: vec![(1, 2)], skill_points: 3, feats: vec![8], known: vec![0x14], removed: vec![] };
        let frame = write(&m, 24, 8, 1);
        // The creature's level before is 23: its +1 is a multiple of 4, so the ability is read.
        let mut w = Fake::permissive().with(Ask::CreatureLevel(PC), 23);
        let h = dispatch(&mut w, 1, &frame).unwrap();
        assert_eq!((h.ret, h.read as usize), (Some(1), frame.len() - 3));
        assert_eq!(w.calls, vec![Call::LevelUp { player: 1, creature: PC, message: m.clone() }]);
        // Another level: the ability byte is not there, so the same bytes read differently and
        // leave bytes (0).
        let mut w = Fake::permissive().with(Ask::CreatureLevel(PC), 22);
        assert_eq!(dispatch(&mut w, 1, &frame).unwrap().ret, Some(0));
        assert!(w.calls.is_empty());
        // A player with no object is refused; an object that is no creature answers 0.
        let mut w = Fake::permissive().with(Ask::PlayerObject(1), super::super::NONE);
        assert!(matches!(dispatch(&mut w, 1, &frame), Err(Decline::Refused(_))));
        let mut w = Fake::permissive().with(Ask::IsCreature(PC), 0);
        assert_eq!(dispatch(&mut w, 1, &frame).unwrap().ret, Some(0));
        // Only minor 0.
        let mut other = frame.clone();
        other[2] = 1;
        assert_eq!(dispatch(&mut Fake::permissive(), 1, &other).unwrap().ret, Some(0));
    }
}
