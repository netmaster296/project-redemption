//! A world for the handlers' unit tests: answers from a table, then a fallback, and the calls
//! made, in order.

use std::collections::HashMap;

use super::{Ask, Call, Res, Server};

pub(crate) struct Fake {
    pub answers: HashMap<Ask, u32>,
    /// What an Ask not in the table gets.
    pub fallback: fn(&Ask) -> u32,
    pub calls: Vec<Call>,
    /// What `act` answers (by a call's Debug name, up to the first space or brace), 1 by default.
    pub returns: HashMap<&'static str, u32>,
    pub item_out: u32,
    /// What `point_out` gives (the cheat handler's location out parameter).
    pub point: super::Vec3,
    /// What the CRT's `rand` gives, in order (the cheat handler's smite); 1 when used up.
    pub rands: std::collections::VecDeque<u32>,
}

impl Fake {
    pub fn new() -> Self {
        Fake { answers: HashMap::new(), fallback: |_| 0, calls: Vec::new(), returns: HashMap::new(), item_out: super::NONE, point: [0; 3], rands: Default::default() }
    }

    /// A world where the player (any id) has a commandable creature `PC` with stats in area
    /// `AREA`, every object exists and is a creature, and the rest answers 0.
    pub fn permissive() -> Self {
        Fake { fallback: permissive, ..Fake::new() }
    }

    pub fn with(mut self, q: Ask, a: u32) -> Self {
        self.answers.insert(q, a);
        self
    }

    /// Whether `frame` is read whole (nothing left, no overflow) by the handlers over this world.
    pub fn reads_whole(mut self, frame: &[u8]) -> bool {
        matches!(super::handle(&mut self, 1, frame), Ok(h) if h.read as usize == frame.len() - 3)
    }

    pub fn returning(mut self, call: &'static str, value: u32) -> Self {
        self.returns.insert(call, value);
        self
    }
}

pub(crate) const PC: u32 = 0x10;
pub(crate) const AREA: u32 = 0x3;

fn permissive(q: &Ask) -> u32 {
    use super::{INVALID, NONE};
    match q {
        Ask::PlayerExists(_) => 1,
        Ask::PlayerObject(_) => PC,
        Ask::Exists(_) | Ask::IsCreature(_) | Ask::IsObject(_) | Ask::HasStats(_) => 1,
        Ask::CreatureById(_) | Ask::ItemById(_) | Ask::PlaceableById(_) => 1,
        Ask::Commandable(_) => 1,
        Ask::Area(_) => AREA,
        Ask::Kind(_) => 5,
        Ask::ModuleTagObject(_) => INVALID,
        Ask::AttemptedTarget(_) | Ask::RoundTarget(_) => INVALID,
        Ask::CanCast { .. } => 1,
        Ask::FactionCount(_) => 1,
        Ask::EquipScreenMember => u32::MAX,
        Ask::BaseItemExists(_) => 1,
        Ask::BaseItemSlots(_) => u32::MAX,
        Ask::PartyNpc(_) | Ask::ItemInSlot { .. } | Ask::FirstAction(_) | Ask::SpeedTableFloat(_) => NONE,
        Ask::EffectOfType { .. } => NONE,
        Ask::ModuleExists | Ask::ServerParts => 1,
        // The recorded level-up message carries an ability byte (the level before is 3 mod 4);
        // KOTOR II has eight skills.
        Ask::CreatureLevel(_) => 3,
        Ask::SkillCount => 8,
        _ => 0,
    }
}

pub(crate) fn name(c: &Call) -> String {
    let d = format!("{c:?}");
    d.split([' ', '{', '(']).next().unwrap_or_default().to_string()
}

impl Server for Fake {
    fn ask(&mut self, q: Ask) -> Res<u32> {
        Ok(match self.answers.get(&q) {
            Some(&a) => a,
            None => (self.fallback)(&q),
        })
    }

    fn act(&mut self, c: Call) -> Res<u32> {
        if matches!(c, Call::Cheat(super::cheat::CheatCall::Rand)) {
            self.calls.push(c);
            return Ok(self.rands.pop_front().unwrap_or(1));
        }
        let r = self.returns.iter().find(|(k, _)| **k == name(&c)).map_or(1, |(_, v)| *v);
        self.calls.push(c);
        Ok(r)
    }

    fn last_item_out(&mut self) -> Res<u32> {
        Ok(self.item_out)
    }

    fn point_out(&mut self) -> Res<super::Vec3> {
        Ok(self.point)
    }
}
