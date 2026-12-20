use crate::creature::CreatureStats;
use crate::rules_load::Spell;
use crate::stats::{ClassSlot, RulesStats};
use tsl_rules::SpellLike;

impl ClassSlot {
    pub fn known_talent(&self, kind: u8, index: u8) -> u32 {
        if kind != 0 {
            return u32::MAX;
        }
        self.known[0].get(index as usize).map_or(u32::MAX, |&t| t as u32)
    }

    pub fn spell_uses_of(&self, kind: u8) -> u8 {
        if kind == 0 { self.spell_uses } else { 0 }
    }

    pub fn set_spell_uses_of(&mut self, kind: u8, uses: u8) {
        if kind == 0 {
            self.spell_uses = uses;
        }
    }

    pub fn spell_slots_of(&self, kind: u8) -> u8 {
        if kind == 0 { self.spell_slots } else { 0 }
    }

    pub fn set_spell_slots_of(&mut self, kind: u8, slots: u8) {
        if kind == 0 {
            self.spell_slots = slots;
        }
    }

    pub fn known_count(&self, kind: u8) -> Option<u32> {
        self.known.get(kind as usize).map(|l| l.len() as u32 & 0xffff)
    }

    pub fn knows(&self, kind: u8, talent: i32) -> Option<bool> {
        let count = self.known_count(kind)? as usize;
        Some(self.known[kind as usize].iter().take(count).any(|&t| t == talent))
    }
}

impl RulesStats {
    /// The slot a class index names when it is below the class count.
    fn slot_below_count(&self, slot: u8) -> Option<&ClassSlot> {
        if slot < self.class_count { self.classes.get(slot as usize) } else { None }
    }

    pub fn set_class_drained(&mut self, slot: u8, drained: u8) {
        if slot < self.class_count
            && let Some(c) = self.classes.get_mut(slot as usize)
        {
            c.drained = drained;
        }
    }

    pub fn class_known_talent(&self, slot: u8, kind: u8, index: u8) -> u32 {
        self.slot_below_count(slot).map_or(u32::MAX, |c| c.known_talent(kind, index))
    }

    pub fn class_known_count(&self, slot: u8, kind: u8) -> Option<u32> {
        match self.slot_below_count(slot) {
            Some(c) => c.known_count(kind),
            None => Some(0),
        }
    }

    pub fn class_spell_uses(&self, slot: u8, kind: u8) -> u8 {
        self.slot_below_count(slot).map_or(0, |c| c.spell_uses_of(kind))
    }

    pub fn add_spell_like(&mut self, spell: i32, flags: u8, level: u8) {
        let mut e = new_spell_like();
        e.spell = spell;
        e.ready = flags as i32;
        e.uses = level;
        self.spell_like.push(e);
    }

    pub fn set_combat_byte_12b(&mut self, value: u8, update: impl FnOnce(&mut RulesStats)) {
        self.combat_info[3] = value;
        update(self);
    }

    pub fn set_combat_byte_12c(&mut self, value: u8, update: impl FnOnce(&mut RulesStats)) {
        self.combat_info[4] = value;
        update(self);
    }
}

impl CreatureStats {
    /// : on the stats' creature (its body compiles to
    /// `return 0`: the checks after its first jump are unreachable), plus the signed NaturalAC
    /// . GetArmorClass and GetArmorClassVersus call it.
    pub fn natural_armor_class(&self) -> i32 {
        dead_creature_check() + self.natural_ac as i8 as i32
    }
}

pub fn dead_creature_check() -> i32 {
    0
}

pub fn empty_claw_slot(_flag: u32) -> u32 {
    if dead_creature_check() != 0 {
        unreachable!("is 0");
    }
    0
}

/// : a spell-like ability as constructed: spell 0, ready
/// (flags) 1, caster level 0.
pub fn new_spell_like() -> SpellLike {
    SpellLike { spell: 0, ready: 1, uses: 0 }
}

pub fn metamagic_adjustment(flag: u8) -> u8 {
    match flag {
        1 => 2,
        2 => 1,
        4 => 3,
        8 => 4,
        0x10 | 0x20 => 1,
        _ => 0,
    }
}

impl Spell {
    pub fn priority_at(&self, index: u8) -> u32 {
        priority_at(&self.priorities, index)
    }
}

/// body: the priority at the index, -1 at the count (the byte
/// : the list's length cut to a byte) or past.
pub fn priority_at(priorities: &[i32], index: u8) -> u32 {
    let count = priorities.len() as u8;
    if index < count { priorities[index as usize] as u32 } else { u32::MAX }
}

pub fn class_name_text(tlk: &mut tsl_formats::exo::TlkTable, name: u32) -> tsl_formats::exo::ExoString {
    let mut entry = tsl_formats::exo::TlkEntryOut { text: tsl_formats::exo::ExoString::new(), sound: tsl_formats::exo::ExoResRef::new(), length: 0 };
    tlk.fetch(name, &mut entry, 0);
    tsl_formats::exo::ExoString::from_exo(&entry.text)
}

/// : CSWSDialog's speaker cache entry as GetSpeaker's
/// `new` constructs it: OBJECT_INVALID, then an empty CExoString (tsl-dialogue's
/// `(u32, Vec<u8>)` pair).
pub fn new_speaker_entry() -> (u32, Vec<u8>) {
    (0x7f00_0000, Vec::new())
}

/// (address, what) of the accessors here, for tools/progress.py (creature_lifted.rs lists them).
pub const ACCESSORS: &[(u32, &str)] = &[
    (0x006a_4080, ": a class slot's kind-0 talent at an index (ClassSlot::known_talent)"),
    (0x006a_40d0, ": a class slot's spell uses (ClassSlot::spell_uses_of)"),
    (0x006a_4100, ": a class slot's spell uses set (ClassSlot::set_spell_uses_of)"),
    (0x006a_4130, ": a class slot's spell slots (ClassSlot::spell_slots_of)"),
    (0x006a_4160, ": a class slot's spell slots set (ClassSlot::set_spell_slots_of)"),
    (0x006a_4190, ": a class slot's talent count (ClassSlot::known_count)"),
    (0x006a_41c0, ": a class slot knows a talent (ClassSlot::knows)"),
    (0x006a_4230, ": a spell-like ability constructed (new_spell_like)"),
    (0x006a_2050, ": CSWRules' metamagic level adjustment (metamagic_adjustment)"),
    (0x006a_8ea0, ": the slot-16 check, 0 as compiled (empty_claw_slot)"),
    (0x006b_6ab0, ": a class slot's drained levels set (RulesStats::set_class_drained)"),
    (0x006b_87b0, ": a class's talent at an index (RulesStats::class_known_talent)"),
    (0x006b_8800, ": a class's talent count (RulesStats::class_known_count)"),
    (0x006b_9600, ": a class's spell uses (RulesStats::class_spell_uses)"),
    (0x006b_a7d0, ": a spell-like ability appended (RulesStats::add_spell_like)"),
    (0x006b_ad60, ": the natural armor class (CreatureStats::natural_armor_class)"),
    (0x006b_c3d0, ": the combat byte set, UpdateCombatInformation (RulesStats::set_combat_byte_12b)"),
    (0x006b_c400, ": the combat byte set, UpdateCombatInformation (RulesStats::set_combat_byte_12c)"),
    (0x006c_0b00, ": the spell-like list's Add, 16 then doubling (layout: RulesStats::add_spell_like's Vec::push)"),
    (0x006c_11c0, ": CSWSpell's priority at an index (Spell::priority_at)"),
    (0x006c_7f60, ": a speaker cache entry constructed (new_speaker_entry; tsl-dialogue's speakers)"),
    (0x006f_9150, "CSWClass::GetNameText: the class's name from the talk table (class_name_text; base-oracle)"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(known: [Vec<i32>; 2], uses: u8, slots: u8) -> ClassSlot {
        ClassSlot { known, spell_uses: uses, spell_slots: slots, class: 3, level: 5, drained: 0 }
    }

    #[test]
    fn a_slot_answers_kind_zero_only() {
        let s = slot([vec![10, 20, -1], vec![7]], 4, 6);
        assert_eq!((s.known_talent(0, 0), s.known_talent(0, 2), s.known_talent(0, 3)), (10, u32::MAX, u32::MAX));
        assert_eq!(s.known_talent(1, 0), u32::MAX, "kind 1 isn't read by");
        assert_eq!((s.spell_uses_of(0), s.spell_uses_of(1), s.spell_slots_of(0), s.spell_slots_of(2)), (4, 0, 6, 0));
        let mut t = s.clone();
        t.set_spell_uses_of(1, 9);
        t.set_spell_slots_of(1, 9);
        assert_eq!(t, s, "another kind writes nothing");
        t.set_spell_uses_of(0, 1);
        t.set_spell_slots_of(0, 2);
        assert_eq!((t.spell_uses, t.spell_slots), (1, 2));
        assert_eq!((s.known_count(0), s.known_count(1), s.known_count(2)), (Some(3), Some(1), None));
        assert_eq!((s.knows(0, 20), s.knows(0, 7), s.knows(1, 7), s.knows(3, 7)), (Some(true), Some(false), Some(true), None));
    }

    #[test]
    fn the_stats_test_the_slot_against_the_class_count() {
        let mut r = RulesStats { class_count: 1, ..RulesStats::default() };
        r.classes[0] = slot([vec![5], vec![]], 3, 0);
        r.classes[1] = slot([vec![6], vec![]], 8, 0);
        assert_eq!((r.class_known_talent(0, 0, 0), r.class_known_talent(1, 0, 0)), (5, u32::MAX), "slot 1 is at the count");
        assert_eq!((r.class_known_count(0, 0), r.class_known_count(1, 0)), (Some(1), Some(0)));
        assert_eq!((r.class_spell_uses(0, 0), r.class_spell_uses(1, 0)), (3, 0));
        r.set_class_drained(1, 9);
        assert_eq!(r.classes[1].drained, 0, "not below the count: untouched");
        r.set_class_drained(0, 2);
        assert_eq!(r.classes[0].drained, 2);
    }

    #[test]
    fn the_small_ones_match_expected() {
        assert_eq!([1, 2, 4, 8, 0x10, 0x20, 0, 3, 0x40, 0xff].map(metamagic_adjustment), [2, 1, 3, 4, 1, 1, 0, 0, 0, 0]);
        assert_eq!(new_spell_like(), SpellLike { spell: 0, ready: 1, uses: 0 });
        let mut r = RulesStats::default();
        r.add_spell_like(77, 2, 9);
        assert_eq!(r.spell_like.last(), Some(&SpellLike { spell: 77, ready: 2, uses: 9 }));
        let mut updates = 0;
        r.set_combat_byte_12b(5, |_| updates += 1);
        r.set_combat_byte_12c(6, |_| updates += 1);
        assert_eq!((r.combat_info[3], r.combat_info[4], updates), (5, 6, 2));
        assert_eq!(empty_claw_slot(0), 0);
        assert_eq!(empty_claw_slot(1), 0);
        assert_eq!(new_speaker_entry(), (0x7f00_0000, Vec::new()));
    }


}
