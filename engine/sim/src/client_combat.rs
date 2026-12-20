//! What the server tells the clients of a fight, kept until a client (redemption) takes it: the
//! bolts and the attack rounds
//! that go with an attack animation in the creature's update (WriteGameObjUpdate_UpdateObject's
//! 0x4 bit: 0x2719 and 0x277d send the round's attacks, tsl-net `update::Attack`).
//!
//! The client side is tsl-render's combat_fx.rs ( "Combat as the client draws
//! it").

use tsl_net::update::{Attack, anim_sends_attacks, attack_damage};
use tsl_world::ObjectId;
use tsl_world::combat_view::CombatRecord;
use tsl_world::round::CombatRound;

#[derive(Clone, Debug, PartialEq)]
pub struct ClientShot {
    pub attacker: u32,
    pub target: u32,
    pub origin: [f32; 3],
    pub point: [f32; 3],
    pub travel: u32,
    pub result: u8,
    pub hand: u32,
    pub ammunition: u8,
    pub sniper: bool,
    pub onward: u32,
}

/// An attack animation with the round's attacks as the update sends them (attacks 0 through
/// the round's current attack).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientRound {
    pub attacker: u32,
    pub animation: u16,
    pub attacks: Vec<Attack>,
}

/// The fight's client messages not yet taken (each list keeps its last 256).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientCombat {
    pub shots: Vec<ClientShot>,
    pub rounds: Vec<ClientRound>,
}

const KEPT: usize = 256;

pub fn round_attacks(round: &CombatRound) -> Vec<Attack> {
    let current = round.get(0xabc, 1) as u8;
    (0..=current.min(6))
        .map(|i| {
            let shorts: [i16; 14] = std::array::from_fn(|k| round.attack_get(i, 0x1c + 2 * k, 2) as u16 as i16);
            Attack {
                target: tsl_net::ids::ServerId(round.attack_get(i, 0xc, 4)).client(),
                w12: round.attack_get(i, 0x12, 2) as u16,
                w14: round.attack_get(i, 0x14, 2) as u16,
                w08: round.attack_get(i, 0x8, 2) as u16,
                b5c: round.attack_get(i, 0x5c, 1) as u8,
                w64: round.attack_get(i, 0x64, 2) as u16,
                damage: attack_damage(&shorts),
                b40: round.attack_get(i, 0x40, 4),
                b48: round.attack_get(i, 0x48, 4),
                b3a: round.attack_get(i, 0x3a, 1) as u8,
            }
        })
        .collect()
}

impl ClientCombat {
    /// What a combat record holds for the clients: its shots, and for each attack animation it
    /// set, the attacker's round as it stands (`position` and `round` look the creature up).
    pub fn take(&mut self, record: &CombatRecord, position: impl Fn(ObjectId) -> Option<[f32; 3]>, round: impl Fn(ObjectId) -> Option<Vec<Attack>>) {
        for s in &record.shots {
            self.shots.push(ClientShot {
                attacker: s.attacker.0,
                target: s.target,
                origin: position(s.attacker).unwrap_or(s.point),
                point: s.point,
                travel: s.travel,
                result: s.result,
                hand: s.hand,
                ammunition: s.ammunition,
                sniper: s.sniper,
                onward: s.field_18,
            });
        }
        for &(c, animation) in &record.animations {
            if anim_sends_attacks(animation)
                && let Some(attacks) = round(c)
            {
                self.rounds.push(ClientRound { attacker: c.0, animation, attacks });
            }
        }
        let excess = self.shots.len().saturating_sub(KEPT);
        self.shots.drain(..excess);
        let excess = self.rounds.len().saturating_sub(KEPT);
        self.rounds.drain(..excess);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_sends_its_attacks_through_the_current_one() {
        let mut r = CombatRound::default();
        r.set(0xabc, 1, 1);
        r.attack_set(0, 0xc, 4, 0x1234);
        r.attack_set(0, 0x12, 2, 0x271e);
        r.attack_set(0, 0x8, 2, 1500);
        r.attack_set(0, 0x5c, 1, 1);
        r.attack_set(0, 0x1c, 2, 7);
        r.attack_set(0, 0x1e, 2, 0xffff);
        r.attack_set(0, 0x20, 2, 3);
        r.attack_set(1, 0x5c, 1, 4);
        r.attack_set(1, 0x40, 4, 1);
        let a = round_attacks(&r);
        assert_eq!(a.len(), 2);
        assert_eq!((a[0].target.server().raw(), a[0].w12, a[0].w08, a[0].b5c, a[0].damage), (0x1234, 0x271e, 1500, 1, 10));
        assert_eq!((a[1].b5c, a[1].b40), (4, 1));
    }
}
