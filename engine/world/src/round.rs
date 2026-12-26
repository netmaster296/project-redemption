//! A fresh round is the constructor's: its seven attacks zeroed (the constructor's last
//! memset), the pause's "by whom" and the targets OBJECT_INVALID, the two flags and
//! set, the discharge counter 0xff. ClearAllAttacks puts
//! an attack into its no-attack state (damage -1, target invalid, the notes cleared) when a
//! round starts.

use std::collections::VecDeque;

use tsl_combat::Message;
use tsl_rules::game_effect::GameEffect;
use tsl_rules::{Note, RoundField};

pub const ROUND_SIZE: usize = 0xb2c;
pub const ATTACK_SIZE: usize = 0x17c;
/// The constructor builds seven attacks from +4 (GetAttack indexes them unchecked);
/// ClearAllAttacks resets the first five.
pub const ATTACKS: usize = 7;
pub const ATTACKS_AT: usize = 4;
pub const CLEARED_ATTACKS: usize = 5;
/// An attack history entry.
pub const HISTORY_ENTRY: usize = 0xe8;

const INVALID: u32 = 0x7f00_0000;

/// One entry of an attack's history: the swing's index, result, special attack, kind
/// its delay, the damage slots and the notes, as copies them (and
/// copies them back into the attack when the swing is delivered).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry(pub [u8; HISTORY_ENTRY]);

/// An attack's lists (CExoArrayLists in the game, owned by the attack).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttackLists {
    /// : effects for the target, applied when the attack lands (event 5).
    pub effects: Vec<GameEffect>,
    /// : event data for the attacker itself (event 0x13).
    pub self_events: Vec<GameEffect>,
    /// : messages for the clients (event 0x16).
    pub messages: Vec<Message>,
    /// : the attack history.
    pub history: Vec<HistoryEntry>,
    /// and : the attack's debug strings (CExoStrings: AttackDebugText and
    /// DamageDebugText of the saved round), their text.
    pub attack_debug: Vec<u8>,
    pub damage_debug: Vec<u8>,
}

/// A CSWSCombatRoundAction (0x88 bytes) of the round's action list: what
/// AddAttackAction fills, and what AIActionCombat reads back
/// (tsl-combat's, with ClearData's zeros as its default).
pub use tsl_combat::RoundActionData as RoundAction;

/// The round.
#[derive(Clone, Debug, PartialEq)]
pub struct CombatRound {
    pub bytes: Box<[u8; ROUND_SIZE]>,
    /// The CSWSCreature fields the round and the resolvers keep beside it (tsl-combat's
    /// `CreatureField` offsets: the attack targets, the last special, the result class, the
    /// flat damage bonus counter...), as (offset, value).
    pub creature_fields: Vec<(u16, u32)>,
    pub client_variants: (u32, u32),
    /// Each attack's lists.
    pub lists: Vec<AttackLists>,
    /// : the action list, ordered by `due`.
    pub actions: VecDeque<RoundAction>,
    /// : the action popped for the active combat round (kept so HUD queue displays feat/power/item icons, R2-25).
    pub taken: Option<RoundAction>,
    pub special_attacks: Vec<u16>,
    pub special_attack_ids: Vec<u16>,
}

/// Equal when every byte and list is (an effect's floats compare by value, as `Effect`'s do).
impl Eq for AttackLists {}

impl Eq for CombatRound {}

impl Default for CombatRound {
    /// The constructor: its fields as it sets them; the attacks zeroed (its last
    /// memset over the seven), and as the heap left them (0 here).
    fn default() -> CombatRound {
        let mut r = CombatRound { creature_fields: Vec::new(), client_variants: (0, 0), bytes: Box::new([0; ROUND_SIZE]), lists: (0..ATTACKS).map(|_| AttackLists::default()).collect(), actions: VecDeque::new(), taken: None, special_attacks: Vec::new(), special_attack_ids: Vec::new() };
        r.set(0xaac, 4, INVALID);
        r.set(0xad4, 4, 1);
        r.set(0xad8, 4, 1);
        r.set(0xadc, 4, INVALID);
        r.set(0xac4, 1, 0xff);
        r.set(0xafc, 4, INVALID);
        r.set(0xb20, 4, INVALID);
        r
    }
}

impl CombatRound {
    /// Where attack `i` starts (GetAttack: a negative index is 0; not checked above).
    pub fn attack_offset(i: u8) -> usize {
        ATTACKS_AT + i as usize * ATTACK_SIZE
    }

    /// A field of the round, zero-extended (1, 2 or 4 bytes; 0 outside the round).
    pub fn get(&self, offset: usize, width: u8) -> u32 {
        let b = &self.bytes;
        match width {
            1 => b.get(offset).map_or(0, |&v| v as u32),
            2 => b.get(offset..offset + 2).map_or(0, |s| u16::from_le_bytes([s[0], s[1]]) as u32),
            _ => b.get(offset..offset + 4).map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])),
        }
    }

    /// Writes a field (`value` cut to its width; nothing outside the round).
    pub fn set(&mut self, offset: usize, width: u8, value: u32) {
        let bytes = value.to_le_bytes();
        let width = width as usize;
        if let Some(s) = self.bytes.get_mut(offset..offset + width) {
            s.copy_from_slice(&bytes[..width]);
        }
    }

    /// A field of attack `i`.
    pub fn attack_get(&self, i: u8, offset: usize, width: u8) -> u32 {
        self.get(Self::attack_offset(i) + offset, width)
    }

    pub fn attack_set(&mut self, i: u8, offset: usize, width: u8, value: u32) {
        self.set(Self::attack_offset(i) + offset, width, value)
    }

    /// The attack's lists (fresh ones past the seven).
    pub fn lists(&self, i: u8) -> &AttackLists {
        static EMPTY: std::sync::OnceLock<AttackLists> = std::sync::OnceLock::new();
        self.lists.get(i as usize).unwrap_or_else(|| EMPTY.get_or_init(AttackLists::default))
    }

    pub fn lists_mut(&mut self, i: u8) -> &mut AttackLists {
        let n = i as usize;
        if self.lists.len() <= n {
            self.lists.resize_with(n + 1, AttackLists::default);
        }
        &mut self.lists[n]
    }

    /// tsl-rules' RoundField.
    pub fn field(&self, field: RoundField) -> u32 {
        match field {
            RoundField::CurrentAttack => self.get(0xabc, 1),
            RoundField::Offhand => self.get(0xac0, 4),
            RoundField::AttackCount => self.get(0xae0, 4),
            RoundField::OffhandAttacks => self.get(0xae8, 4),
            RoundField::ExtraAttacks => self.get(0xaf0, 4),
            RoundField::OtherExtraAttacks => self.get(0xaf4, 4),
            RoundField::State => self.get(0xb1c, 1),
        }
    }

    /// The current attack's index.
    pub fn current_attack(&self) -> u8 {
        self.get(0xabc, 1) as u8
    }

    pub fn attack_kind(&self, i: u8) -> u8 {
        self.attack_get(i, 0x3a, 1) as u8
    }

    pub fn attack_ranged(&self, i: u8) -> i32 {
        self.attack_get(i, 0x40, 4) as i32
    }

    pub fn attack_special(&self, i: u8) -> u16 {
        self.attack_get(i, 0x64, 2) as u16
    }

    /// A note of an attack, at its offset and width.
    pub fn note(&self, i: u8, note: Note) -> u32 {
        self.attack_get(i, note.offset(), note.width())
    }

    pub fn set_note(&mut self, i: u8, note: Note, value: u32) {
        self.attack_set(i, note.offset(), note.width(), value)
    }

    pub fn reset_attack(&mut self, i: u8) {
        let at = Self::attack_offset(i);
        if at + ATTACK_SIZE > ROUND_SIZE {
            return;
        }
        let s = |r: &mut CombatRound, off: usize, w: u8, v: u32| r.set(at + off, w, v);
        s(self, 0, 1, 0xff);
        s(self, 4, 4, 0);
        s(self, 8, 2, 0);
        s(self, 0x18, 4, 0);
        for slot in 0..15 {
            s(self, 0x1c + 2 * slot, 2, 0xffff);
        }
        s(self, 0x5c, 1, 0);
        s(self, 0x60, 4, 0);
        s(self, 0xc, 4, INVALID);
        s(self, 0x10, 2, 0);
        s(self, 0x12, 2, 0x2711);
        s(self, 0x14, 2, 0);
        s(self, 0x3c, 1, 0);
        s(self, 0x64, 2, 0);
        s(self, 0x3b, 1, 0);
        s(self, 0x66, 2, 0xff);
        s(self, 0x68, 4, 0);
        s(self, 0x6c, 4, 0);
        s(self, 0x70, 4, 0);
        s(self, 0x3a, 1, 0);
        s(self, 0x44, 4, 0);
        s(self, 0x40, 4, 0);
        s(self, 0x48, 4, 0);
        s(self, 0x4c, 4, 0);
        s(self, 0x50, 4, 0);
        s(self, 0x54, 1, 0);
        s(self, 0x58, 4, 0);
        s(self, 0x74, 4, INVALID);
        let lists = self.lists_mut(i);
        lists.effects.clear();
        lists.self_events.clear();
        lists.messages.clear();
        lists.history.clear();
        lists.attack_debug.clear();
        lists.damage_debug.clear();
        s(self, 0xb8, 4, 0);
        s(self, 0xbc, 4, 0);
        self.clear_attack_notes(i);
        self.clear_critical_notes(i);
        self.clear_defense_notes(i);
        self.clear_damage_notes(i);
        self.clear_save_notes(i);
        self.clear_deflection_notes(i);
    }

    /// CSWSCombatRound::ClearAllAttacks: resets the first five attacks' byte fields, and clears
    /// all allocated attack list vectors (including slots >= 5) so heap buffers never leak.
    pub fn clear_all_attacks(&mut self) {
        for i in 0..CLEARED_ATTACKS {
            self.reset_attack(i as u8);
        }
        for lists in self.lists.iter_mut().skip(CLEARED_ATTACKS) {
            lists.effects.clear();
            lists.self_events.clear();
            lists.messages.clear();
            lists.history.clear();
            lists.attack_debug.clear();
            lists.damage_debug.clear();
        }
    }

    pub fn clear_attack_notes(&mut self, i: u8) {
        let at = Self::attack_offset(i) + 0xc0;
        for k in 0..8 {
            self.set(at + k, 1, 0);
        }
        self.set(at + 8, 4, 0);
        for k in 0xc..=0x15 {
            self.set(at + k, 1, 0);
        }
        self.set(at + 0x18, 4, 0);
        self.set(at + 0x1c, 4, 0);
        for k in 0x20..=0x27 {
            self.set(at + k, 1, 0);
        }
        self.set(at + 0x28, 4, 0);
        self.set(at + 0x2c, 1, 0);
    }

    pub fn clear_critical_notes(&mut self, i: u8) {
        let at = Self::attack_offset(i) + 0xf0;
        for (off, w) in [(0usize, 1u8), (4, 4), (8, 1), (0xc, 4), (0x10, 1), (0x11, 1)] {
            self.set(at + off, w, 0);
        }
    }

    pub fn clear_defense_notes(&mut self, i: u8) {
        let at = Self::attack_offset(i) + 0x104;
        for k in 0..9 {
            self.set(at + k, 1, 0);
        }
    }

    pub fn clear_damage_notes(&mut self, i: u8) {
        let at = Self::attack_offset(i) + 0x110;
        for k in 0..0xc {
            self.set(at + k, 1, 0);
        }
        self.set(at + 0xc, 4, 0x102);
        self.set(at + 0x10, 1, 0);
        for k in 0..15 {
            self.set(at + 0x12 + 2 * k, 2, 0xffff);
        }
    }

    pub fn clear_save_notes(&mut self, i: u8) {
        let at = Self::attack_offset(i) + 0x140;
        self.set(at, 4, INVALID);
        for k in 4..0xc {
            self.set(at + k, 1, 0);
        }
        self.set(at + 0xc, 1, 0xff);
        self.set(at + 0x10, 4, 0);
        self.set(at + 0x14, 4, 0);
    }

    pub fn clear_deflection_notes(&mut self, i: u8) {
        let at = Self::attack_offset(i) + 0x158;
        self.set(at, 1, 0);
        self.set(at + 4, 4, 0);
        for k in 8..0xe {
            self.set(at + k, 1, 0);
        }
        self.set(at + 0x10, 4, 0);
        self.set(at + 0x14, 1, 0);
        self.set(at + 0x15, 1, 0);
        self.set(at + 0x18, 4, 0);
        self.set(at + 0x1c, 4, 0);
        for k in 0x20..0x24 {
            self.set(at + k, 1, 0);
        }
    }

    pub fn construct_attack(&mut self, i: u8) {
        for off in [0x68, 0x6c, 0x70] {
            self.attack_set(i, off, 4, 0);
        }
        let lists = self.lists_mut(i);
        *lists = AttackLists::default();
        self.reset_attack(i);
    }

    /// CSWSCombatRound::GetSpellActionPending: an action of kind 2 due by
    /// the round's timer anywhere in the list.
    pub fn spell_action_pending(&self) -> bool {
        let timer = self.get(0xa94, 4) as i32;
        self.actions.iter().any(|a| a.due <= timer && a.kind == 2)
    }

    /// : the head action taken off the list (RemoveHead), answered when it
    /// is due by the timer; one not yet due is dropped all the same (the game leaks it).
    pub fn take_due_action(&mut self) -> Option<RoundAction> {
        let timer = self.get(0xa94, 4) as i32;
        self.actions.pop_front().filter(|a| a.due <= timer)
    }

    pub fn remove_all_actions(&mut self) {
        self.actions.clear();
    }

    /// : the last action taken off and freed
    /// whether there was one.
    pub fn drop_last_action(&mut self) -> bool {
        self.actions.pop_back().is_some()
    }

    pub fn remove_spell_action(&mut self) {
        self.actions.retain(|a| a.kind != 2);
    }

    pub fn insert_action(&mut self, action: RoundAction, index: i32) {
        if self.actions.len() >= 4 {
            return;
        }
        if index == -1 {
            match self.actions.iter().position(|a| action.due < a.due) {
                Some(at) => self.actions.insert(at, action),
                None => self.actions.push_back(action),
            }
            return;
        }
        let at = index.max(0) as usize;
        if at >= self.actions.len() {
            self.actions.push_back(action);
        } else {
            self.actions.insert(at, action);
        }
    }

    pub fn taken_kind(&self) -> u8 {
        self.get(0xb24, 1) as u8
    }

    pub fn set_taken_kind(&mut self, kind: u8) {
        self.set(0xb24, 1, kind as u32);
    }

    /// : the swings this round, as the callers take it (a byte).
    fn swings(&self) -> i32 {
        (self.get(0xae0, 4).wrapping_add(self.get(0xae4, 4)) & 0xff) as i32
    }

    pub fn special_attack(&self, n: i32) -> u16 {
        let mut c = 0i32;
        let mut i = self.current_attack() as i32;
        while i < self.swings() {
            if c == n {
                return self.attack_get_at(i, 0x64, 2) as u16;
            }
            c = c.wrapping_add(1);
            i += 1;
        }
        for &special in &self.special_attacks {
            if c == n {
                return special;
            }
            c = c.wrapping_add(1);
        }
        0
    }

    pub fn special_attack_id(&self, n: i32) -> u16 {
        let mut c = 0i32;
        if n < self.swings() {
            let mut i = self.current_attack() as i32;
            while i < self.swings() {
                if self.attack_get_at(i, 0x64, 2) as u16 != 0 {
                    if c == n {
                        return self.attack_get_at(i, 0x66, 2) as u16;
                    }
                    c = c.wrapping_add(1);
                }
                i += 1;
            }
        }
        for &id in &self.special_attack_ids {
            if c == n {
                return id;
            }
            c = c.wrapping_add(1);
        }
        0xffff
    }

    /// GetAttack(i) for any index (the callers' bytes go past the seven: outside the round, 0).
    fn attack_get_at(&self, i: i32, offset: usize, width: u8) -> u32 {
        self.get(ATTACKS_AT + i.max(0) as usize * ATTACK_SIZE + offset, width)
    }

    /// : into the list before the first action due later (the list is
    /// kept ordered by `due`), or at its end; at most four actions.
    pub fn add_action(&mut self, action: RoundAction) {
        if self.actions.len() >= 4 {
            return;
        }
        match self.actions.iter().position(|a| action.due < a.due) {
            Some(at) => self.actions.insert(at, action),
            None => self.actions.push_back(action),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_round_is_the_constructors() {
        let r = CombatRound::default();
        assert_eq!(r.get(0xaac, 4), INVALID);
        assert_eq!(r.get(0xac4, 1), 0xff);
        assert_eq!((r.get(0xad4, 4), r.get(0xad8, 4)), (1, 1));
        assert_eq!(r.attack_get(0, 0x1c, 2), 0, "the attacks are zeroed, not reset");
        assert_eq!(r.field(RoundField::State), 0);
    }

    #[test]
    fn reset_attacks_are_the_no_attack_state() {
        let mut r = CombatRound::default();
        r.attack_set(2, 0x5c, 1, 2);
        r.set_note(2, Note::Strength, 5);
        r.clear_all_attacks();
        assert_eq!(r.attack_get(2, 0x1c, 2), 0xffff);
        assert_eq!(r.attack_get(2, 0xc, 4), INVALID);
        assert_eq!(r.attack_get(2, 0x12, 2), 0x2711);
        assert_eq!(r.attack_get(2, 0x5c, 1), 0);
        assert_eq!(r.note(2, Note::Strength), 0);
        assert_eq!(r.attack_get(2, 0x110 + 0xc, 4), 0x102);
        assert_eq!(r.attack_get(2, 0x140, 4), INVALID);
        // The sixth and seventh attacks are left alone.
        r.attack_set(6, 0x1c, 2, 7);
        r.clear_all_attacks();
        assert_eq!(r.attack_get(6, 0x1c, 2), 7);
    }

    #[test]
    fn actions_stay_ordered_by_their_due_time() {
        let mut r = CombatRound::default();
        r.add_action(RoundAction { due: 5, kind: 1, ..RoundAction::default() });
        r.add_action(RoundAction { due: 0, kind: 2, ..RoundAction::default() });
        r.add_action(RoundAction { due: 5, kind: 3, ..RoundAction::default() });
        assert_eq!(r.actions.iter().map(|a| a.kind).collect::<Vec<_>>(), [2, 1, 3]);
    }
}
