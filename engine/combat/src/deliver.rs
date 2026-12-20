use tsl_rules::RoundField;

use crate::data::base_damage;
use crate::resolve::current;
use crate::*;

/// The AI event types the delivery queues (.rdata constants).
pub mod event {
    /// : apply an effect (CGameEffect).
    pub const APPLY_EFFECT: u32 = 5;
    /// : the attack data (the target's combat messages).
    pub const ATTACK: u32 = 15;
    pub const SELF: u32 = 19;
    /// : a message (CSWCCMessageData).
    pub const MESSAGE: u32 = 22;
    /// : the player's creature took a critical hit (data 0x14).
    pub const CRITICAL_HIT: u32 = 27;
}

/// The damage effect.
pub const EFFECT_DAMAGE: u16 = 38;
/// Its integers (SetNumIntegers).
pub const DAMAGE_INTEGERS: u32 = 0x16;

/// : a hit (1-3). (Its -1 case reads the creature, but every caller passes
/// a byte.)
pub fn is_hit(result: u8) -> bool {
    (1..=3).contains(&result)
}

/// : a miss (4-6).
pub fn is_miss(result: u8) -> bool {
    (4..=6).contains(&result)
}

/// : deflected or parried (8-10).
pub fn is_deflected(result: u8) -> bool {
    (8..=10).contains(&result)
}

/// CSWPartyTable::GetIsMember(id): one of the twelve NPCs' objects, in the party.
pub fn party_member_id<W: tsl_rules::Server + ?Sized>(w: &W, id: u32) -> Answer<bool> {
    let Some(npc) = (0..12).find(|&n| w.npc_object(n) == id) else { return Ok(false) };
    let count = w.party_count()?;
    Ok((0..count.max(0) as usize).any(|i| w.party_member_npc(i) == npc))
}

/// The attack's notes read as the messages read them.
struct Notes<'w, W: CombatWorld + ?Sized> {
    w: &'w W,
    a: W::Attack,
}

impl<W: CombatWorld + ?Sized> Notes<'_, W> {
    fn get(&self, offset: usize, width: u8) -> u32 {
        self.w.attack_get(self.a, AttackField::At(offset as u16, width))
    }
    /// A byte, zero-extended.
    fn u8(&self, offset: usize) -> u32 {
        self.get(offset, 1)
    }
    /// A byte, sign-extended.
    fn i8(&self, offset: usize) -> u32 {
        self.get(offset, 1) as u8 as i8 as i32 as u32
    }
    fn u16(&self, offset: usize) -> u32 {
        self.get(offset, 2)
    }
    fn i16(&self, offset: usize) -> u32 {
        self.get(offset, 2) as u16 as i16 as i32 as u32
    }
    fn u32(&self, offset: usize) -> u32 {
        self.get(offset, 4)
    }
}

pub fn summary<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target_id: u32) -> Answer<()> {
    let victim = w.creature_by_id(target_id)?;
    let Some(round) = w.combat_round(c) else { return Ok(()) };
    let attack = w.attack(round, w.round_field(round, RoundField::CurrentAttack) as u8);
    let mut damage = base_damage(w, attack);
    if let Some(v) = victim
        && (party_member_id(w, target_id)? || w.dying(v) != 0)
        && let Some(multiplier) = w.difficulty_multiplier()?
    {
        if !w.floats_exact() {
            return Err(Left);
        }
        // fild, fmul dword, _ftol.
        damage = tsl_rules::ftol(damage as f64 * multiplier as f64);
    }
    let n = Notes { w: &*w, a: attack };
    let message = Message::new(0)
        .int(0, n.u8(0x5c))
        .int(1, n.u16(0x64))
        .int(2, n.u8(0xc1).wrapping_add(n.i8(0xc2)))
        .int(3, n.i8(0x104))
        .int(4, damage as u32)
        .int(5, n.u32(0xfc))
        .int(6, n.u32(0x44))
        .int(7, n.u32(0x4c))
        .int(8, n.u8(0x145))
        .int(9, n.u32(0x150))
        .int(10, n.u32(0xd8))
        .int(11, n.u32(0xdc))
        .object(0, w.creature_id(c))
        .object(1, target_id);
    w.feedback(c, Feedback::Summary, None, message.clone());
    if let Some(v) = victim {
        w.feedback(v, Feedback::Summary, None, message);
    }
    Ok(())
}

/// The attack roll's feedback.
fn attack_roll_message<W: CombatWorld + ?Sized>(n: &Notes<W>) -> Message {
    Message::new(0)
        .int(0, n.u8(0xc1).wrapping_add(n.i8(0xc2)))
        .int(1, n.u8(0xc1))
        .int(2, n.i8(0xc2))
        .int(3, n.i8(0xc3))
        .int(4, n.i8(0xc4))
        .int(5, n.u16(0x64))
        .int(6, n.i8(0xc6))
        .int(7, n.u32(0xc8))
        .int(8, n.i8(0xcd))
        .int(9, n.i8(0xce))
        .int(10, n.u8(0xcf))
        .int(11, n.i8(0xd0))
        .int(12, n.u8(0xd1))
        .int(13, n.i8(0xd2))
        .int(14, n.i8(0xd3))
        .int(15, n.i8(0xd4))
        .int(16, n.i8(0xd5))
        .int(17, n.u8(0xc7))
        .int(18, n.i8(0xcc))
        .int(19, n.u32(0xd8))
        .int(20, n.u32(0xdc))
        .int(21, n.i8(0xe0))
        .int(22, n.u8(0xe1))
        .int(23, n.i8(0xe2))
        .int(24, n.u8(0xe3))
        .int(25, n.i8(0xe4))
        .int(26, n.u8(0xe5))
        .int(27, n.i8(0xe6))
        .int(28, n.i8(0xe7))
        .int(29, n.u32(0xe8))
        .int(30, n.i8(0xec))
}

/// The critical hit's.
fn critical_message<W: CombatWorld + ?Sized>(n: &Notes<W>) -> Message {
    Message::new(0)
        .int(0, n.u8(0xc1))
        .int(1, n.u8(0xf0))
        .int(2, n.u32(0xf4))
        .int(3, n.u8(0xf8).wrapping_add(n.i8(0xc2)))
        .int(4, n.i8(0x104))
        .int(5, n.u8(0x100))
        .int(6, n.u32(0xfc))
}

fn armor_class_message<W: CombatWorld + ?Sized>(n: &Notes<W>) -> Message {
    (0..9).fold(Message::new(0), |m, i| m.int(i, n.i8(0x104 + i)))
}

/// The damage's: the 15 slots, then the damage notes.
fn damage_message<W: CombatWorld + ?Sized>(n: &Notes<W>) -> Message {
    let m = (0..15).fold(Message::new(0), |m, i| m.int(i, n.i16(0x1c + 2 * i)));
    m.int(15, n.u8(0x110))
        .int(16, n.i8(0x114))
        .int(17, n.u16(0x64))
        .int(18, n.u8(0x111))
        .int(19, n.u8(0x112))
        .int(20, n.u8(0x113))
        .int(21, n.u8(0x115))
        .int(22, n.i8(0x101))
        .int(23, n.u8(0x116))
        .int(24, n.u8(0x117))
        .int(25, n.u8(0x118))
        .int(26, n.u8(0x119))
        .int(27, n.u8(0x11a))
        .int(28, n.u8(0x11b))
        .int(29, n.u32(0x11c))
        .int(30, n.i8(0x120))
}

fn save_message<W: CombatWorld + ?Sized>(n: &Notes<W>) -> Message {
    let m = Message::new(0).object(0, n.u32(0xc));
    let m = (0..8).fold(m, |m, i| m.int(i, n.u8(0x144 + i)));
    m.int(8, n.i8(0x14c))
}

/// The deflection's: the target, the deflection notes.
fn deflection_message<W: CombatWorld + ?Sized>(n: &Notes<W>) -> Message {
    Message::new(0)
        .object(0, n.u32(0xc))
        .int(0, n.u8(0x163))
        .int(1, n.u32(0x15c))
        .int(2, n.u32(0x168))
        .int(3, n.u8(0x158))
        .int(4, n.u8(0x161))
        .int(5, n.u8(0x160))
        .int(6, n.u8(0x164))
        .int(7, n.u8(0x165))
        .int(8, n.i8(0x162))
        .int(9, n.u8(0x16c))
        .int(10, n.u8(0x16d))
        .int(11, n.u32(0x170))
        .int(12, n.u32(0x174))
        .int(13, n.i8(0x179))
        .int(14, n.u8(0x178))
        .int(15, n.i8(0x17b))
        .int(16, n.u8(0x17a))
}

pub fn deliver<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, ranged: u32, target_id: u32) -> Answer<()> {
    let (_, attack) = current(w, c)?;
    let attacker = w.creature_id(c);
    let result = w.attack_get(attack, AttackField::Result) as u8;
    if target_id == w.server_player_creature_id()? && result == 2 {
        let ms = if ranged != 0 { w.attack_get(attack, AttackField::At(0x10, 2)) } else { 0 };
        w.add_event(0, ms, attacker, target_id, event::CRITICAL_HIT, EventData::Value(0x14))?;
    }
    let bolt = w.attack_get(attack, AttackField::Ranged) != 0;
    if !bolt || w.attack_get(attack, AttackField::At(4, 4)) != 0 {
        summary(w, c, target_id)?;
        let n = Notes { w: &*w, a: attack };
        let mut sends = vec![
            (Feedback::AttackRoll, attack_roll_message(&n)),
            (Feedback::Critical, critical_message(&n)),
            (Feedback::ArmorClass, armor_class_message(&n)),
            (Feedback::Damage, damage_message(&n)),
        ];
        if n.u32(0x154) != 0 {
            sends.push((Feedback::Save, save_message(&n)));
        }
        if is_deflected(result) {
            sends.push((Feedback::Deflection, deflection_message(&n)));
        }
        for (kind, message) in sends {
            w.feedback(c, kind, Some(target_id), message);
        }
    }
    if ranged == 0 { melee_delivery(w, c, target_id, 1) } else { w.ranged_delivery(c, target_id) }
}

pub fn melee_delivery<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target_id: u32, attacks: i32) -> Answer<()> {
    let round = w.combat_round(c).need()?;
    let attacker = w.creature_id(c);
    let mut delay = 0i32;
    for i in 0..attacks.max(0) {
        // Past the round's five attacks the game reads other memory: left to it.
        if i >= 5 {
            return Err(Left);
        }
        let attack = w.attack(round, i as u8);
        w.add_event(0, i as u32, attacker, target_id, event::ATTACK, EventData::Attack(attack))?;
        if is_hit(w.attack_get(attack, AttackField::Result) as u8) {
            let mut ints: Vec<(u32, i32)> = (0..15).map(|slot| (slot as u32, signed(w, attack, AttackField::Damage(slot)))).collect();
            let half = w.attack_get(attack, AttackField::At(8, 2)) as i32 / 2;
            ints.extend([(15, 1), (16, half), (19, 1), (21, 1)]);
            let effect = NewEffect { kind: EFFECT_DAMAGE, duration_type: 0, creator: attacker, integers: DAMAGE_INTEGERS, ints, flags: 0, duration: 0.0, objects: Vec::new(), linked: Vec::new(), floats: Vec::new() };
            w.add_event(0, delay as u32, attacker, target_id, event::APPLY_EFFECT, EventData::Effect(effect))?;
            for j in 0..w.list_len(attack, AttackList::Messages).max(0) as usize {
                let message = w.list_entry(attack, AttackList::Messages, j);
                w.add_event(0, delay as u32, attacker, target_id, event::MESSAGE, EventData::Entry(message))?;
            }
            w.set_list_len(attack, AttackList::Messages, 0);
            let mut j = 0usize;
            while (j as i32) < w.list_len(attack, AttackList::Effects) {
                let effect = w.list_entry(attack, AttackList::Effects, j);
                match w.creature_by_id(target_id)? {
                    Some(victim) => w.apply_effect(victim, effect, 0, 0)?,
                    None => w.add_event(0, delay as u32, attacker, target_id, event::APPLY_EFFECT, EventData::Entry(effect))?,
                }
                w.clear_list_entry(attack, AttackList::Effects, j);
                j += 1;
            }
            w.set_list_len(attack, AttackList::Effects, 0);
            for j in 0..w.list_len(attack, AttackList::SelfEvents).max(0) as usize {
                let entry = w.list_entry(attack, AttackList::SelfEvents, j);
                w.add_event(0, delay as u32, attacker, attacker, event::SELF, EventData::Entry(entry))?;
            }
            w.set_list_len(attack, AttackList::SelfEvents, 0);
        } else {
            if client_id(attacker) == w.client_player_creature_id()? {
                w.client_note(client_id(target_id), 2, 0);
            }
            // Co-op: a guest's creature that missed sees the note over the target.
            w.guest_note(attacker, client_id(target_id), 2, 0);
        }
        delay = delay.wrapping_add(w.attack_get(attack, AttackField::At(0x14, 2)) as i32 / 2);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_sort_into_hits_misses_and_deflections() {
        let hits: Vec<u8> = (0..=12).filter(|&r| is_hit(r)).collect();
        let misses: Vec<u8> = (0..=12).filter(|&r| is_miss(r)).collect();
        let deflected: Vec<u8> = (0..=12).filter(|&r| is_deflected(r)).collect();
        assert_eq!((hits, misses, deflected), (vec![1, 2, 3], vec![4, 5, 6], vec![8, 9, 10]));
    }
}
