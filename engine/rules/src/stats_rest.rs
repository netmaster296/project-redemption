//! The others of the package live where their data is (tools/progress.py counts them through
//! `stats_lifted.rs`): AdjustSpellUsesPerDay in attributes.rs, SetMovementRate in tsl-world's
//! creature.rs, the item and text helpers in tsl-world's stats_text.rs, CSWRules' constructor
//! in tsl-world's rules_load.rs, the character sheet's store in tsl-net's schedule/sheet.rs.

pub fn add_force_fraction(acc: f32, amount: f32) -> (f32, i16) {
    let acc = (acc as f64 + amount as f64) as f32;
    // `test ah, 1` after fcomp: C0 is set for less than and for unordered.
    let below = (acc as f64).partial_cmp(&0.0).is_none_or(|o| o.is_lt());
    let whole = if below { (acc as f64).ceil() } else { (acc as f64).floor() } as f32;
    let whole = crate::ftol(whole as f64) as i16;
    let left = (acc as f64 - whole as i32 as f64) as f32;
    (left, whole)
}

/// What calls, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignmentCall<C> {
    /// : a Steam achievement (0x1e at 100, 0x1f at 0, 4 for a loss, 3 for a gain).
    Achievement(i32),
    /// on the server's global variable table: the
    /// number global "G_PC_Align_Val" takes the new alignment's low byte.
    SetGlobalNumber(&'static str, u8),
    /// on a creature: its alignment worked out again from its influence.
    RefreshAlignment(C),
    /// on the stats' creature: the alignment's client-side state (light, dark or
    /// neither by ).
    ClientAlignment(C),
    /// CSWSCreatureStats::UpdateCombatInformation.
    UpdateCombatInformation,
}

/// What reads and writes.
pub trait Alignment {
    type Creature: Copy;
    /// The stats' creature; the shift reads through it without a null check
    /// (None is the game's crash: the adapters decline).
    fn creature(&self) -> Option<Self::Creature>;
    /// CSWSCreature : a player-made character.
    fn player_made(&self, c: Self::Creature) -> i32;
    /// CSWSCreature : a party member.
    fn party_member(&self, c: Self::Creature) -> i32;
    fn alignment(&self) -> i16;
    fn influence(&self) -> i16;
    fn set_alignment(&mut self, value: i16);
    fn set_influence(&mut self, value: i16);
    /// CSWPartyTable::GetNPCObject(npc, 0, 1) (OBJECT_INVALID when the NPC isn't out).
    fn party_npc_object(&self, npc: i32) -> u32;
    /// CServerExoApp::GetCreatureByGameObjectID.
    fn creature_by_id(&self, id: u32) -> Option<Self::Creature>;
    fn call(&mut self, call: AlignmentCall<Self::Creature>);
}

fn shifted(old: i16, amount: i16, floor: i32) -> i16 {
    let sum = old as i32 + amount as i32;
    let v = if sum.min(100) < 0 { 0 } else { sum.min(100) as i16 };
    (v as i32).clamp(floor, 100) as i16
}

/// - The player's own character: good/evil moves (clamped 0..100); at 100
/// achievement 0x1e, at 0 achievement 0x1f; a loss achievement 4, a gain 3; unless `quiet`
/// the number global G_PC_Align_Val takes the new value and each of the 12 party NPCs that is
/// out and has a creature has its alignment worked out again.
/// - Anyone else: good/evil moves (clamped 0..100).
///
/// Then on the creature, and UpdateCombatInformation. Left (Err) where the game would
/// read through a null creature.
pub fn shift_alignment<W: Alignment + ?Sized>(w: &mut W, amount: i16, quiet: bool) -> Result<(), crate::Left> {
    let c = w.creature().ok_or(crate::Left)?;
    if w.player_made(c) != 0 {
        let v = shifted(w.alignment(), amount, 0);
        w.set_alignment(v);
        if v == 100 {
            w.call(AlignmentCall::Achievement(0x1e));
        } else if v == 0 {
            w.call(AlignmentCall::Achievement(0x1f));
        }
        if amount < 0 {
            w.call(AlignmentCall::Achievement(4));
        } else if amount > 0 {
            w.call(AlignmentCall::Achievement(3));
        }
        if !quiet {
            w.call(AlignmentCall::SetGlobalNumber("G_PC_Align_Val", v as u8));
            for npc in 0..12 {
                let id = w.party_npc_object(npc);
                if id == 0x7f00_0000 {
                    continue;
                }
                if let Some(other) = w.creature_by_id(id) {
                    w.call(AlignmentCall::RefreshAlignment(other));
                }
            }
        }
    } else if w.party_member(c) != 0 {
        let v = shifted(w.influence(), amount, -1);
        w.set_influence(v);
        w.call(AlignmentCall::RefreshAlignment(c));
    } else {
        let v = shifted(w.alignment(), amount, 0);
        w.set_alignment(v);
    }
    // `if (stats + 0x24 != 0)`: the creature again.
    if let Some(c) = w.creature() {
        w.call(AlignmentCall::ClientAlignment(c));
    }
    w.call(AlignmentCall::UpdateCombatInformation);
    Ok(())
}

/// What reads and writes.
pub trait ConSetter {
    /// : the CON base score.
    fn set_con_base(&mut self, value: u8);
    /// (GetCONStat): the score with the race's and the effects' parts.
    fn con_stat(&self) -> u8;
    /// : the cached CON modifier.
    fn set_con_modifier(&mut self, value: u8);
    /// The creature's virtual GetMaxHitPoints(1) (slot 0x98) and GetCurrentHitPoints(1) (slot
    /// 0x9c), as shorts.
    fn max_hit_points(&self) -> i16;
    fn current_hit_points(&self) -> i16;
    /// CSWSObject::SetCurrentHitPoints(hp) on the creature.
    fn set_current_hit_points(&mut self, hp: i32);
}

pub fn set_con_base<W: ConSetter + ?Sized>(w: &mut W, score: u8, adjust: i32) {
    w.set_con_base(score);
    let before = if adjust == 1 { w.max_hit_points() } else { 0 };
    let modifier = crate::tables::stat_modifier(w.con_stat()) as u8;
    w.set_con_modifier(modifier);
    if adjust == 1 {
        let after = w.max_hit_points() as i32 - before as i32;
        let current = w.current_hit_points() as i32;
        w.set_current_hit_points(current + after);
    }
}

pub fn tag_lowercase(text: &[u8]) -> Vec<u8> {
    text.iter().map(|b| b.to_ascii_lowercase()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// by the instructions: fadd into a float, floor (or ceil below 0), the short
    /// the remainder; bits compared.
    #[test]
    fn the_force_fraction_keeps_what_is_left() {
        assert_eq!(add_force_fraction(0.5, 0.75), (0.25, 1));
        assert_eq!(add_force_fraction(0.0, -1.25), (-0.25, -1));
        assert_eq!(add_force_fraction(0.0, 0.0), (0.0, 0));
        // 0.1f + 0.2f in doubles is 0.30000000447034836, rounded to the float 0x3e99999a.
        let (left, whole) = add_force_fraction(0.1, 0.2);
        assert_eq!((left.to_bits(), whole), (0x3e99_999a, 0));
        // 2.9f + 0.2f: 3.0999999 as a float, 3 whole, 0.0999999 left.
        let (left, whole) = add_force_fraction(2.9, 0.2);
        assert_eq!(whole, 3);
        let acc = (2.9f32 as f64 + 0.2f32 as f64) as f32;
        assert_eq!(left.to_bits(), ((acc as f64 - 3.0) as f32).to_bits());
        // Below 0 the ceil: -0.5f + -1.0f = -1.5f, ceil -1, -0.5 left.
        assert_eq!(add_force_fraction(-0.5, -1.0), (-0.5, -1));
        // NaN: unordered takes the ceil branch, _ftol2 gives 0x80000000, the short 0.
        let (left, whole) = add_force_fraction(f32::NAN, 1.0);
        assert!(left.is_nan());
        assert_eq!(whole, 0);
    }

    #[derive(Default)]
    struct Fake {
        player_made: i32,
        party_member: i32,
        alignment: i16,
        influence: i16,
        npcs: Vec<u32>,
        calls: Vec<AlignmentCall<u32>>,
    }

    impl Alignment for Fake {
        type Creature = u32;
        fn creature(&self) -> Option<u32> {
            Some(7)
        }
        fn player_made(&self, _: u32) -> i32 {
            self.player_made
        }
        fn party_member(&self, _: u32) -> i32 {
            self.party_member
        }
        fn alignment(&self) -> i16 {
            self.alignment
        }
        fn influence(&self) -> i16 {
            self.influence
        }
        fn set_alignment(&mut self, v: i16) {
            self.alignment = v;
        }
        fn set_influence(&mut self, v: i16) {
            self.influence = v;
        }
        fn party_npc_object(&self, npc: i32) -> u32 {
            self.npcs.get(npc as usize).copied().unwrap_or(0x7f00_0000)
        }
        fn creature_by_id(&self, id: u32) -> Option<u32> {
            (id != 0x900).then_some(id + 1)
        }
        fn call(&mut self, call: AlignmentCall<u32>) {
            self.calls.push(call);
        }
    }

    use AlignmentCall::*;

    /// The player's character: the clamp at 100, achievements 0x1e then 3, the global, each NPC
    /// that is out and has a creature (0x900 has none), UpdateCombatInformation.
    #[test]
    fn the_player_shifts_and_the_party_follows() {
        let mut w = Fake { player_made: 1, alignment: 95, npcs: vec![0x7f00_0000, 0x800, 0x900, 0x7f00_0000, 0x801], ..Default::default() };
        shift_alignment(&mut w, 10, false).unwrap();
        assert_eq!(w.alignment, 100);
        assert_eq!(w.calls, vec![Achievement(0x1e), Achievement(3), SetGlobalNumber("G_PC_Align_Val", 100), RefreshAlignment(0x801), RefreshAlignment(0x802), ClientAlignment(7), UpdateCombatInformation]);
        // Quiet, down to 0: achievements 0x1f and 4, no global, no NPCs.
        let mut w = Fake { player_made: 1, alignment: 3, npcs: vec![0x800], ..Default::default() };
        shift_alignment(&mut w, -50, true).unwrap();
        assert_eq!(w.alignment, 0);
        assert_eq!(w.calls, vec![Achievement(0x1f), Achievement(4), ClientAlignment(7), UpdateCombatInformation]);
        // No change: neither end, neither direction.
        let mut w = Fake { player_made: 1, alignment: 50, ..Default::default() };
        shift_alignment(&mut w, 0, true).unwrap();
        assert_eq!((w.alignment, w.calls.len()), (50, 2));
    }

    /// A party member's influence (never below 0 though the last clamp allows -1); anyone
    /// else's good/evil.
    #[test]
    fn a_party_member_moves_its_influence() {
        let mut w = Fake { party_member: 1, influence: 10, alignment: 40, ..Default::default() };
        shift_alignment(&mut w, -30, false).unwrap();
        assert_eq!((w.influence, w.alignment), (0, 40));
        assert_eq!(w.calls, vec![RefreshAlignment(7), ClientAlignment(7), UpdateCombatInformation]);
        let mut w = Fake { influence: 10, alignment: 40, ..Default::default() };
        shift_alignment(&mut w, i16::MAX, false).unwrap();
        assert_eq!((w.influence, w.alignment), (10, 100));
        assert_eq!(w.calls, vec![ClientAlignment(7), UpdateCombatInformation]);
        assert_eq!(shifted(-200, -200, 0), 0);
        assert_eq!(shifted(100, 1, -1), 100);
        assert_eq!(shifted(20, 5, -1), 25);
    }

    struct Con {
        base: u8,
        bonus: u8,
        modifier: u8,
        max_per_point: i16,
        current: i16,
        log: Vec<String>,
    }

    impl ConSetter for Con {
        fn set_con_base(&mut self, v: u8) {
            self.base = v;
            self.log.push(format!("base {v}"));
        }
        fn con_stat(&self) -> u8 {
            self.base + self.bonus
        }
        fn set_con_modifier(&mut self, v: u8) {
            self.modifier = v;
        }
        fn max_hit_points(&self) -> i16 {
            self.modifier as i8 as i16 * self.max_per_point
        }
        fn current_hit_points(&self) -> i16 {
            self.current
        }
        fn set_current_hit_points(&mut self, hp: i32) {
            self.log.push(format!("hp {hp}"));
        }
    }

    /// : the base is stored before the first maximum is read (the maximum follows
    /// the cached modifier, 10 hit points a point here); with adjust 1 the hit points follow the
    /// maximum's change (modifier +1 -> +3: +20); with 0 they aren't touched. The modifier is
    /// CalcStatModifier of GetCONStat (14 + 2 = 16: +3).
    #[test]
    fn the_con_setter_moves_the_hit_points_only_when_asked() {
        let mut w = Con { base: 12, bonus: 2, modifier: 1, max_per_point: 10, current: 50, log: vec![] };
        set_con_base(&mut w, 14, 1);
        assert_eq!((w.modifier, w.log.clone()), (3, vec!["base 14".to_string(), "hp 70".to_string()]));
        let mut w = Con { base: 12, bonus: 0, modifier: 0, max_per_point: 10, current: 50, log: vec![] };
        set_con_base(&mut w, 8, 0);
        assert_eq!((w.modifier, w.log), ((-1i8) as u8, vec!["base 8".to_string()]));
    }

    #[test]
    fn the_tag_is_lowercased_in_the_c_locale() {
        assert_eq!(tag_lowercase(&[b'K', b'r', b'_', b'Z', 0xc4]), vec![b'k', b'r', b'_', b'z', 0xc4]);
    }
}
