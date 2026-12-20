//! CSWSCreature::GetTotalEffectBonus: the effects' bonus of one kind - attack (1)
//! saves (3), abilities (4), skills (5) - totalled from the creature's sorted effect list and
//! stacked by source as the game stacks them (its 108 slots kept inside the creature, here on
//! the stack). Damage (2) rolls dice and adds damage to the attack: legacy-hook's combat
//! answers it.

use crate::stats::{FEAT_SAVES_BY_HIT_POINTS, has_feat};
use crate::*;

/// What GetTotalEffectBonus is asked to total (besides attack, which stacks differently).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bonus {
    /// Effect types 26/27: (save kind 1-3, versus kind), each effect's integers 1 and 2 (0
    /// matches any); the amount is integer 0.
    Save { kind: u8, versus: u8 },
    /// Types 36/37: the ability (integer 0); the amount is integer 1.
    Ability(u8),
    /// Types 55/56: the skill (integer 0, 0xff any); the amount is integer 1.
    Skill(u8),
}

/// How one kind of bonus is totalled.
#[derive(Clone, Copy, Debug)]
pub struct Totalling {
    /// Where the stats keep the first index of these effects in the sorted list, and the type
    /// past which the walk stops.
    pub first: EffectGroup,
    pub last: u16,
    pub increase: u16,
    pub decrease: u16,
    /// The integer holding the amount.
    pub amount: usize,
    /// Decreases from the same source add up (abilities) instead of the strongest counting.
    pub decreases_add_up: bool,
    pub increase_cap: i32,
    pub decrease_cap: i32,
}

impl Bonus {
    pub fn totalling(self) -> Totalling {
        match self {
            Bonus::Save { .. } => Totalling {
                first: EffectGroup::Save,
                last: 27,
                increase: 26,
                decrease: 27,
                amount: 0,
                decreases_add_up: false,
                increase_cap: 60,
                decrease_cap: 60,
            },
            Bonus::Ability(_) => Totalling {
                first: EffectGroup::Ability,
                last: 37,
                increase: 36,
                decrease: 37,
                amount: 1,
                decreases_add_up: true,
                increase_cap: 60,
                decrease_cap: 90,
            },
            Bonus::Skill(_) => Totalling {
                first: EffectGroup::Skill,
                last: 56,
                increase: 55,
                decrease: 56,
                amount: 1,
                decreases_add_up: false,
                increase_cap: 90,
                decrease_cap: 90,
            },
        }
    }

    /// Whether an effect with these integers (`int(n)`) counts, against a target of this race
    /// and alignment group (-1 for no target), with `any_race` the rules' race count.
    pub fn applies(self, int: impl Fn(usize) -> i32, any_race: i32, race: i32, group: i32) -> bool {
        let race_ok = |r: i32| r == any_race || r == race;
        let group_ok = |g: i32| g == 0 || g == group;
        match self {
            Bonus::Save { kind, versus } => {
                let (save, against) = (int(1), int(2));
                (save == 0 || save == kind as i32) && (against == 0 || against == versus as i32) && race_ok(int(3)) && group_ok(int(5))
            }
            Bonus::Ability(ability) => int(0) == ability as i32,
            Bonus::Skill(skill) => {
                let which = int(0);
                (which == 0xff || which == skill as i32) && race_ok(int(2)) && group_ok(int(4))
            }
        }
    }
}

/// Where an effect came from, for stacking: an item (its id) or a spell (its id, -1 none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Item(u32),
    Spell(i32),
}

/// The game's 108 stacking slots (kept inside the creature,.., by the game; here on
/// the stack): increases and decreases, each slot holding an amount (-1 for free) and its
/// source, by spell or by item. Filled as GetTotalEffectBonus fills them, quirks included (a
/// slot holding -1 counts as free).
#[derive(Clone)]
pub struct Stacking {
    pub increase: [i32; SLOTS],
    pub decrease: [i32; SLOTS],
    pub increase_spell: [i32; SLOTS],
    pub decrease_spell: [i32; SLOTS],
    pub increase_item: [u32; SLOTS],
    pub decrease_item: [u32; SLOTS],
}

pub const SLOTS: usize = 0x6c;
const NO_ITEM: u32 = 0x7f00_0000;

impl Default for Stacking {
    fn default() -> Stacking {
        Stacking::new()
    }
}

impl Stacking {
    pub fn new() -> Stacking {
        Stacking {
            increase: [-1; SLOTS],
            decrease: [-1; SLOTS],
            increase_spell: [-1; SLOTS],
            decrease_spell: [-1; SLOTS],
            increase_item: [NO_ITEM; SLOTS],
            decrease_item: [NO_ITEM; SLOTS],
        }
    }

    /// One effect: the strongest from each source counts (or, with `add_up`, a source's
    /// amounts add up); a new source takes the first free slot (if any is left).
    pub fn add(&mut self, increase: bool, source: Source, amount: i32, add_up: bool) {
        let (values, spells, items) = if increase {
            (&mut self.increase, &mut self.increase_spell, &mut self.increase_item)
        } else {
            (&mut self.decrease, &mut self.decrease_spell, &mut self.decrease_item)
        };
        let mut found = false;
        for i in 0..SLOTS {
            // A spell id of -1 isn't looked for: each such effect takes a slot of its own.
            let same = match source {
                Source::Item(id) => items[i] == id,
                Source::Spell(id) => id != -1 && spells[i] == id,
            };
            if !same {
                continue;
            }
            found = true;
            if add_up {
                values[i] = values[i].wrapping_add(amount);
            } else if values[i] < amount {
                values[i] = amount;
                break;
            }
        }
        if !found && let Some(i) = values.iter().position(|&v| v == -1) {
            match source {
                Source::Item(id) => items[i] = id,
                Source::Spell(id) => spells[i] = id,
            }
            values[i] = amount;
        }
    }

    /// The increases and the decreases, each summed over the slots in use.
    pub fn totals(&self) -> (i32, i32) {
        let sum = |v: &[i32; SLOTS]| v.iter().filter(|&&x| x != -1).fold(0i32, |a, &x| a.wrapping_add(x));
        (sum(&self.increase), sum(&self.decrease))
    }

    /// The bonus: the increases less the decreases, each capped.
    pub fn net(&self, t: &Totalling) -> i32 {
        self.net_with(t, 0)
    }

    /// The same with `extra` added to the increases before they're capped.
    pub fn net_with(&self, t: &Totalling, extra: i32) -> i32 {
        let (up, down) = self.totals();
        up.wrapping_add(extra).min(t.increase_cap).wrapping_sub(down.min(t.decrease_cap))
    }
}

/// A target's race and alignment group for effects that only count against some; (-1, -1)
/// for none or not a creature.
pub fn versus_filters<W: World + ?Sized>(w: &W, versus: Option<W::Object>) -> Answer<(i32, i32)> {
    let Some(object) = versus else { return Ok((-1, -1)) };
    let Some(creature) = w.object_creature(object)? else { return Ok((-1, -1)) };
    let stats = w.creature_stats(creature).need()?;
    Ok((w.race(stats) as i32, alignment_group(w.alignment(stats))))
}

/// An effect's creator, if it's an item: Some(item id).
pub fn creator_item<W: World + ?Sized>(w: &W, effect: W::Effect) -> Answer<Option<u32>> {
    let item = w.item_by_id(w.effect_creator(effect))?;
    Ok(item.map(|item| w.item_id(item)))
}

/// GetTotalEffectBonus for saves, abilities and skills: walks the creature's effects of the
/// kind (sorted by type, from the index its stats keep), totals increases and decreases by
/// source, caps each and returns the difference; saves also get feat 199's bonus by the share
/// of hit points left.
pub fn effect_bonus<W: World + ?Sized>(w: &W, creature: W::Creature, versus: Option<W::Object>, bonus: Bonus) -> Answer<i32> {
    let any_race = w.race_count()? as i32;
    let (race, group) = versus_filters(w, versus)?;
    let stats = w.creature_stats(creature).need()?;
    let t = bonus.totalling();
    let mut stacking = Stacking::new();
    if w.effect_count(creature) > 0 {
        let mut i = w.first_effect(stats, t.first) as i32;
        while i < w.effect_count(creature) {
            let effect = w.effect(creature, i as usize);
            let kind = w.effect_type(effect);
            if kind > t.last {
                break;
            }
            // CGameEffect::GetInteger doesn't check the count.
            let int = |n: usize| w.effect_int(effect, n);
            if bonus.applies(int, any_race, race, group) && (kind == t.increase || kind == t.decrease) {
                let source = match creator_item(w, effect)? {
                    Some(item) => Source::Item(item),
                    None => Source::Spell(w.effect_spell(effect)),
                };
                let increase = kind == t.increase;
                stacking.add(increase, source, int(t.amount), !increase && t.decreases_add_up);
            }
            i += 1;
        }
    }
    let mut extra = 0;
    if matches!(bonus, Bonus::Save { .. }) && has_feat(w, stats, FEAT_SAVES_BY_HIT_POINTS) {
        extra = hit_point_save_bonus(w, creature)?;
    }
    Ok(stacking.net_with(&t, extra))
}

const EFFECT_ATTACK_INCREASE: u16 = 10;
const EFFECT_ATTACK_DECREASE: u16 = 11;
const ATTACK_CAP: i32 = 60;

/// GetTotalEffectBonus's attack case: attack increases and decreases (types 10/11) for any
/// attack (integer 1 = 0) or this kind (off-hand kind 6 also takes 1 and 3, kind 8 takes 7),
/// for any race or the target's (integer 2) and any alignment group or the target's (4). Those
/// for any attack stack by spell (the strongest of a spell counts; no item sources); those for
/// one kind of attack all add up. Each side is capped at 60.
pub fn attack_effects<W: World + ?Sized>(w: &W, creature: W::Creature, versus: Option<W::Object>, kind: u32) -> Answer<i32> {
    let any_race = w.race_count()? as i32;
    let (race, group) = versus_filters(w, versus)?;
    let stats = w.creature_stats(creature).need()?;
    let mut stacking = Stacking::new();
    let (mut typed_up, mut typed_down) = (0i32, 0i32);
    if w.effect_count(creature) > 0 {
        let mut i = w.first_effect(stats, EffectGroup::Attack) as i32;
        while i < w.effect_count(creature) {
            let effect = w.effect(creature, i as usize);
            let effect_kind = w.effect_type(effect);
            if effect_kind > EFFECT_ATTACK_DECREASE {
                break;
            }
            let int = |n: usize| w.effect_int(effect, n);
            let (attack, against, alignment) = (int(1), int(2), int(4));
            let applies = attack == 0 || attack as u32 == kind || (kind == 6 && (attack == 1 || attack == 3)) || (kind == 8 && attack == 7);
            if (against == any_race || against == race) && (alignment == 0 || alignment == group) && applies {
                let increase = effect_kind == EFFECT_ATTACK_INCREASE;
                if increase || effect_kind == EFFECT_ATTACK_DECREASE {
                    if attack != 0 {
                        let typed = if increase { &mut typed_up } else { &mut typed_down };
                        *typed = typed.wrapping_add(int(0));
                    } else {
                        stacking.add(increase, Source::Spell(w.effect_spell(effect)), int(0), false);
                    }
                }
            }
            i += 1;
        }
    }
    let (up, down) = stacking.totals();
    Ok(typed_up.wrapping_add(up).min(ATTACK_CAP).wrapping_sub(typed_down.wrapping_add(down).min(ATTACK_CAP)))
}

/// The kind of attack the effects are filtered by: the current attack's, unless it has none or
/// `fresh`: then main hand (1) with a right-hand weapon, unarmed (7) without, or off hand (2).
pub fn attack_kind<W: World + ?Sized>(w: &W, creature: W::Creature, fresh: bool, offhand: bool) -> Answer<u32> {
    let kind = w.attack_kind(crate::combat::current_attack(w, creature)?) as u32;
    if kind != 0 && !fresh {
        return Ok(kind);
    }
    Ok(if offhand {
        2
    } else if crate::combat::held(w, creature, crate::stats::SLOT_RIGHT)?.is_some() {
        1
    } else {
        7
    })
}

/// CSWSCreature::GetTotalEffectBonus(kind, versus, &extra, -, fresh, save kind, versus kind
/// skill, ability, off hand, &damage) without its out-arguments: the effects of one
/// kind - 1 attack, 3 saves, 4 abilities, 5 skills; 2 (damage) is left; anything else is 0.
/// (The game also zeroes `extra`: the caller's local.)
#[allow(clippy::too_many_arguments)]
pub fn total_effect_bonus<W: World + ?Sized>(
    w: &W,
    creature: W::Creature,
    kind: u8,
    versus: Option<W::Object>,
    fresh: bool,
    save: u8,
    save_versus: u8,
    skill: u8,
    ability: u8,
    offhand: bool,
) -> Answer<i32> {
    let attack = attack_kind(w, creature, fresh, offhand)?;
    Ok(match kind {
        1 => attack_effects(w, creature, versus, attack)?,
        2 => return Err(Left),
        3 => effect_bonus(w, creature, versus, Bonus::Save { kind: save, versus: save_versus })?,
        4 => effect_bonus(w, creature, versus, Bonus::Ability(ability))?,
        5 => effect_bonus(w, creature, versus, Bonus::Skill(skill))?,
        _ => 0,
    })
}

/// Feat 199's save bonus: +1 to +5 by the share of hit points left (current / maximum as
/// GetTotalEffectBonus computes it: a double quotient stored as a float, times 100 stored as a
/// float), in bands of 10% from 50% down; none at 50% or more, below 0 or for no maximum.
pub fn hit_point_save_bonus<W: World + ?Sized>(w: &W, creature: W::Creature) -> Answer<i32> {
    let current = w.current_hit_points(creature)? as i32;
    let maximum = crate::creature::max_hit_points_virtual(w, creature, true)? as i32;
    Ok(save_bonus_by_share(current, maximum))
}

pub fn save_bonus_by_share(current: i32, maximum: i32) -> i32 {
    let share = (current as f64 / maximum as f64) as f32;
    let percent = (share as f64 * 100.0) as f32 as f64;
    if (40.0..50.0).contains(&percent) {
        1
    } else if (30.0..40.0).contains(&percent) {
        2
    } else if (20.0..30.0).contains(&percent) {
        3
    } else if (10.0..20.0).contains(&percent) {
        4
    } else if (0.0..10.0).contains(&percent) {
        5
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPELL: fn(i32) -> Source = Source::Spell;

    fn save() -> Totalling {
        Bonus::Save { kind: 1, versus: 0 }.totalling()
    }

    #[test]
    fn the_strongest_effect_of_a_source_counts_and_sources_add_up() {
        let mut s = Stacking::new();
        s.add(true, SPELL(5), 2, false);
        s.add(true, SPELL(5), 4, false);
        s.add(true, SPELL(5), 3, false);
        s.add(true, SPELL(6), 1, false);
        s.add(true, Source::Item(0x8000_0010), 2, false);
        s.add(true, Source::Item(0x8000_0010), 1, false);
        s.add(false, SPELL(5), 1, false);
        assert_eq!(s.totals(), (4 + 1 + 2, 1));
        assert_eq!(s.net(&save()), 6);
    }

    #[test]
    fn effects_of_no_spell_each_count() {
        let mut s = Stacking::new();
        s.add(true, SPELL(-1), 2, false);
        s.add(true, SPELL(-1), 2, false);
        assert_eq!(s.totals(), (4, 0));
    }

    #[test]
    fn ability_decreases_from_one_source_add_up() {
        let t = Bonus::Ability(0).totalling();
        let mut s = Stacking::new();
        s.add(false, SPELL(9), 2, t.decreases_add_up);
        s.add(false, SPELL(9), 3, t.decreases_add_up);
        s.add(false, Source::Item(0x8000_0001), 1, t.decreases_add_up);
        s.add(false, Source::Item(0x8000_0001), 1, t.decreases_add_up);
        assert_eq!(s.totals(), (0, 7));
        assert_eq!(s.net(&t), -7);
    }

    #[test]
    fn a_slot_holding_minus_one_is_taken_as_free() {
        let mut s = Stacking::new();
        s.add(true, SPELL(5), -1, false);
        s.add(true, SPELL(7), 3, false);
        // Spell 7 took the slot of spell 5: spell 5 again starts a slot of its own.
        assert_eq!(s.increase_spell[0], 7);
        s.add(true, SPELL(5), 2, false);
        assert_eq!(s.totals(), (5, 0));
    }

    #[test]
    fn totals_are_capped_and_only_108_sources_count() {
        let mut s = Stacking::new();
        for spell in 0..110 {
            s.add(true, SPELL(spell), 1, false);
        }
        assert_eq!(s.totals(), (108, 0));
        assert_eq!(s.net(&save()), 60);
        let skill = Bonus::Skill(3).totalling();
        assert_eq!(s.net(&skill), 90);
        for spell in 0..100 {
            s.add(false, SPELL(spell), 1, false);
        }
        assert_eq!(s.net(&Bonus::Ability(1).totalling()), 60 - 90);
    }

    #[test]
    fn effects_count_by_kind_target_race_and_alignment() {
        let ints = |v: [i32; 6]| move |n: usize| v[n];
        let fort = Bonus::Save { kind: 1, versus: 0 };
        // (amount, save kind, versus kind, race, -, alignment group)
        assert!(fort.applies(ints([2, 0, 0, 30, 0, 0]), 30, -1, -1));
        assert!(fort.applies(ints([2, 1, 0, 30, 0, 0]), 30, -1, -1));
        assert!(!fort.applies(ints([2, 2, 0, 30, 0, 0]), 30, -1, -1));
        assert!(!fort.applies(ints([2, 1, 4, 30, 0, 0]), 30, -1, -1));
        assert!(!fort.applies(ints([2, 1, 0, 6, 0, 0]), 30, -1, -1));
        assert!(fort.applies(ints([2, 1, 0, 6, 0, 3]), 30, 6, 3));
        assert!(!fort.applies(ints([2, 1, 0, 6, 0, 2]), 30, 6, 3));
        assert!(Bonus::Ability(3).applies(ints([3, 2, 0, 0, 0, 0]), 30, -1, -1));
        assert!(!Bonus::Ability(3).applies(ints([2, 2, 0, 0, 0, 0]), 30, -1, -1));
        // (skill, amount, race, -, alignment group)
        assert!(Bonus::Skill(4).applies(ints([0xff, 2, 30, 0, 0, 0]), 30, -1, -1));
        assert!(Bonus::Skill(4).applies(ints([4, 2, 30, 0, 0, 0]), 30, -1, -1));
        assert!(!Bonus::Skill(4).applies(ints([5, 2, 30, 0, 0, 0]), 30, -1, -1));
        assert!(!Bonus::Skill(4).applies(ints([4, 2, 30, 0, 1, 0]), 30, -1, -1));
    }

    #[test]
    fn feat_199_bands_by_the_share_of_hit_points_left() {
        let bonus = save_bonus_by_share;
        assert_eq!(bonus(100, 100), 0);
        assert_eq!(bonus(50, 100), 0);
        assert_eq!(bonus(49, 100), 1);
        assert_eq!(bonus(40, 100), 1);
        assert_eq!(bonus(39, 100), 2);
        assert_eq!(bonus(10, 100), 4);
        assert_eq!(bonus(9, 100), 5);
        assert_eq!(bonus(0, 100), 5);
        assert_eq!(bonus(-1, 100), 0);
        // 1/3 stored as a float, times 100 stored as a float: 33.333332, band 2.
        assert_eq!(bonus(1, 3), 2);
        // 2/5 = 40%: the float product is exactly 40.
        assert_eq!(bonus(2, 5), 1);
        // No maximum: infinity or NaN, no band.
        assert_eq!(bonus(5, 0), 0);
        assert_eq!(bonus(0, 0), 0);
        assert_eq!(bonus(-5, 0), 0);
        // A negative maximum.
        assert_eq!(bonus(0, -3), 5);
    }
}
