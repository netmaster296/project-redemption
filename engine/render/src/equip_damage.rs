//! `range` is the arithmetic over the facts the function reads, in the game's order and with its
//! x87 steps (STR halved or half again by `_ftol` of a double product); `for_creature` reads the
//! facts from tsl-sim's server, the feats through tsl-rules' HasFeat and the effects through
//! tsl-combat's lift of the damage case.

use tsl_sim::script::Runner;
use tsl_world::ObjectId;

use crate::gui_menu::ftol;
use crate::menu_data;

/// The function this module holds whole (tools/progress.py reads this list).
#[allow(dead_code)]

/// The weapon a range is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weapon {
    pub dice: u8,
    pub die: u8,
    /// RangedWeapon, above 0 for a ranged weapon.
    pub ranged: bool,
    /// WeaponWield (+8): 3 and 2 take the STR modifier one and a half times with the left hand empty.
    pub wield: u8,
    /// The creature has the base item's specialization feat.
    pub specialized: bool,
}

/// Everything reads besides the feats.
#[derive(Clone, Copy)]
pub struct Facts<'a> {
    /// The weapon; None for bare hands (the call with no item).
    pub weapon: Option<Weapon>,
    /// The stats' signed byte : the STR modifier.
    pub strength: i8,
    /// The creature's own left slot (0x20) is empty (CSWInventory::GetItemInSlot(0x20)).
    pub left_empty: bool,
    /// The off hand argument (param 6).
    pub offhand: bool,
    /// CSWSCreatureStats::HasFeat.
    pub has_feat: &'a dyn Fn(u16) -> bool,
    /// The damage effects, when the last
    /// argument is set.
    pub effects: Option<(i32, i32)>,
}

/// and : the fists' dice and die (srv-cre-stats-rest's to list; their
/// answers 0 so each stores one value: tsl-combat's combat_info.rs reads the same).
const FISTS: (i32, i32) = (1, 4);

/// The bare-hands feat ladder (0xd1..0xd3, then 0xd4..0xdb): the first one had adds its step to
/// the low end and four times to the high end; the two ladders both apply.
const FISTS_A: [(u16, i32); 3] = [(0xd3, 3), (0xd2, 2), (0xd1, 1)];
const FISTS_B: [(u16, i32); 8] = [(0xdb, 8), (0xda, 7), (0xd9, 6), (0xd8, 5), (0xd7, 4), (0xd6, 3), (0xd5, 2), (0xd4, 1)];
/// Weapon feats of a melee weapon: the first pair/single found adds 6, 4 or 2 to both ends.
const MELEE_FEATS: [(&[u16], i32); 3] = [(&[0x9b, 0xae], 6), (&[0x9a, 0xad], 4), (&[0x99, 0xac], 2)];
/// Ranged weapons: 0x9b, 0x9a, 0x99 (no second numbers), then 0xf4..0xf0 for 8, 6, 4, 2, 1.
const RANGED_FEATS: [(u16, i32); 3] = [(0x9b, 6), (0x9a, 4), (0x99, 2)];
const RANGED_FEATS_B: [(u16, i32); 5] = [(0xf4, 8), (0xf3, 6), (0xf2, 4), (0xf1, 2), (0xf0, 1)];

/// answer: the low and high damage, each at least 1.
pub fn range(f: &Facts) -> (i32, i32) {
    let (mut lo, mut hi);
    match f.weapon {
        None => {
            lo = FISTS.0;
            hi = FISTS.1 * FISTS.0;
            // (The function adds the STR modifier here when it is given a creature; it always is.)
            lo += f.strength as i32;
            hi += f.strength as i32;
            let brawler = tsl_rules::combat::cantina_brawler_extra_str_damage(
                (f.has_feat)(tsl_rules::combat::FEAT_CANTINA_BRAWLER),
                true,
                f.strength as i32,
            );
            lo += brawler;
            hi += brawler;
            if let Some(&(_, n)) = FISTS_A.iter().find(|(feat, _)| (f.has_feat)(*feat)) {
                lo += n;
                hi += 4 * n;
            }
            if let Some(&(_, n)) = FISTS_B.iter().find(|(feat, _)| (f.has_feat)(*feat)) {
                lo += n;
                hi += 4 * n;
            }
        }
        Some(w) => {
            lo = w.dice as i32;
            hi = w.dice as i32 * w.die as i32;
            if !w.ranged {
                let add = if f.offhand {
                    // The off hand: half the modifier, _ftol of the double product.
                    ftol(f.strength as f64 * 0.5)
                } else if f.left_empty && (w.wield == 3 || w.wield == 2) {
                    if f.strength > 0 { ftol(f.strength as f64 * 1.5) } else { f.strength as i32 }
                } else {
                    f.strength as i32
                };
                lo += add;
                hi += add;
                if let Some(&(_, n)) = MELEE_FEATS.iter().find(|(feats, _)| feats.iter().any(|&x| (f.has_feat)(x))) {
                    lo += n;
                    hi += n;
                }
            } else {
                if let Some(&(_, n)) = RANGED_FEATS.iter().find(|(feat, _)| (f.has_feat)(*feat)) {
                    lo += n;
                    hi += n;
                }
                if let Some(&(_, n)) = RANGED_FEATS_B.iter().find(|(feat, _)| (f.has_feat)(*feat)) {
                    lo += n;
                    hi += n;
                }
            }
            if w.specialized {
                lo += 2;
                hi += 2;
            }
        }
    }
    if let Some((value, extra)) = f.effects {
        lo += value + extra;
        hi += value;
    }
    (lo.max(1), hi.max(1))
}

/// The facts for a creature of tsl-sim's server and `range` over them: `item` the weapon's id
/// (None: bare hands), `offhand` and `effects` as the call passes them. None where the server
/// has no creature or rule tables.
pub fn for_creature(r: &mut Runner, id: u32, item: Option<u32>, offhand: bool, effects: bool) -> Option<(i32, i32)> {
    const SLOT_RIGHT: u32 = 0x10;
    const SLOT_LEFT: u32 = 0x20;
    const SLOT_RIGHT2: u32 = 0x4_0000;
    const SLOT_LEFT2: u32 = 0x8_0000;
    const DAMAGE_INCREASE: u16 = 13;
    const DAMAGE_DECREASE: u16 = 14;
    const MASKED_ATTACK_KIND: i32 = 99;

    let c = menu_data::creature(r, id)?;
    let strength = c.stats.rules.ability_modifiers[0];
    let left_empty = menu_data::equipped(r, id, SLOT_LEFT).is_none();
    let active_right = menu_data::equipped(r, id, SLOT_RIGHT).map(|i| i.object.id.0);
    let active_left = menu_data::equipped(r, id, SLOT_LEFT).map(|i| i.object.id.0);
    let set2_right = menu_data::equipped(r, id, SLOT_RIGHT2).map(|i| i.object.id.0);
    let set2_left = menu_data::equipped(r, id, SLOT_LEFT2).map(|i| i.object.id.0);
    let weapon = match item {
        None => None,
        Some(item) => {
            let it = menu_data::find_item(r, id, item)?;
            let b = it.base_item;
            Some((
                menu_data::base_int(r, b, "numdice") as u8,
                menu_data::base_int(r, b, "dietoroll") as u8,
                menu_data::base_int(r, b, "rangedweapon") > 0,
                menu_data::base_int(r, b, "weaponwield") as u8,
                menu_data::base_int(r, b, "specializationfeat"),
            ))
        }
    };

    // Isolate bare-hands (`item == None`) and inactive Weapon Set 2 / unequipped items from the
    // active hand weapons' `DAMAGE_INCREASE`/`DAMAGE_DECREASE` effects (for instance, a Bowcaster
    // sitting in `SLOT_RIGHT` must NEVER bleed its `attack_kind::MAIN` or item-created damage
    // bonuses onto bare fists or Weapon Set 2!). Masking `ints[5]` in-place preserves `c.effects`
    // length/sorting so `effect_ptrs` stay exact, and stashing `0x10`/`0x20` for bare hands lets
    // `effect_bonus_damage` authentically select `attack_kind::UNARMED (7)` (including gloves in
    // `SLOT_HANDS` and Force buffs).
    let isolate_bare_hands = effects && item.is_none();
    let isolate_other_weapon = effects
        && item.is_some_and(|it| Some(it) != active_right && Some(it) != active_left);

    let mut stashed_hands: Vec<(u32, tsl_world::Item)> = Vec::new();
    let mut masked_effects: Vec<(usize, i32)> = Vec::new();

    if (isolate_bare_hands || isolate_other_weapon)
        && let Some(tsl_sim::area::Thing::Creature(cr)) = r
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(id)))
    {
        if isolate_bare_hands {
            let mut kept = Vec::with_capacity(cr.data.equipment.len());
            for (slot, eq) in cr.data.equipment.drain(..) {
                if slot == SLOT_RIGHT || slot == SLOT_LEFT {
                    stashed_hands.push((slot, eq));
                } else {
                    kept.push((slot, eq));
                }
            }
            cr.data.equipment = kept;
        }
        let hand_creators: [Option<u32>; 4] = if isolate_bare_hands {
            [active_right, active_left, set2_right, set2_left]
        } else {
            [active_right, active_left, None, None]
        };
        for (idx, ef) in cr.data.effects.iter_mut().enumerate() {
            if !matches!(ef.kind, DAMAGE_INCREASE | DAMAGE_DECREASE) {
                continue;
            }
            let from_other_hand = hand_creators.iter().flatten().any(|&cid| cid == ef.creator);
            let ef_kind = ef.ints.as_deref().and_then(|v| v.get(5).copied()).unwrap_or(0);
            let weapon_only_kind = isolate_bare_hands && matches!(ef_kind, 1 | 2);
            if (from_other_hand || weapon_only_kind)
                && let Some(ints) = ef.ints.as_mut()
                && ints.len() > 5
            {
                masked_effects.push((idx, ints[5]));
                ints[5] = MASKED_ATTACK_KIND;
            }
        }
    }

    let me = ObjectId(id);
    let result = tsl_sim::combat::with_creature_view(r, id, |v| {
        // The effects need the view mutably, so they are asked before the feats.
        let eff_offhand = if item.is_none() { 0 } else { u32::from(offhand) };
        let effects = if effects { tsl_combat::damage::effect_bonus_damage(v, me, None, 0, 1, eff_offhand).ok().map(|e| (e.value, e.extra)) } else { None };
        let has = |feat: u16| tsl_rules::stats::has_feat(v, me, feat);
        let weapon = weapon.map(|(dice, die, ranged, wield, spec)| Weapon { dice, die, ranged, wield, specialized: spec > 0 && has(spec as u16) });
        let feats: std::collections::HashSet<u16> = FISTS_A
            .iter()
            .chain(FISTS_B.iter())
            .chain(RANGED_FEATS.iter())
            .chain(RANGED_FEATS_B.iter())
            .map(|x| x.0)
            .chain(MELEE_FEATS.iter().flat_map(|x| x.0.iter().copied()))
            .chain(std::iter::once(tsl_rules::combat::FEAT_CANTINA_BRAWLER))
            .filter(|&f| has(f))
            .collect();
        let facts = Facts { weapon, strength, left_empty, offhand, has_feat: &|f| feats.contains(&f), effects };
        range(&facts)
    });

    if (!stashed_hands.is_empty() || !masked_effects.is_empty())
        && let Some(tsl_sim::area::Thing::Creature(cr)) = r
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(id)))
    {
        cr.data.equipment.extend(stashed_hands);
        for (idx, orig) in masked_effects {
            if let Some(ef) = cr.data.effects.get_mut(idx)
                && let Some(ints) = ef.ints.as_mut()
                && ints.len() > 5
            {
                ints[5] = orig;
            }
        }
    }

    result
}

/// Whether tsl-combat declines (the damage effects, kind 2) for the creature: `for_creature` then leaves
/// them out of the range, and the equipment screen says so in its log line.
pub fn effects_declined(r: &mut Runner, id: u32, offhand: bool) -> bool {
    let me = ObjectId(id);
    tsl_sim::combat::with_creature_view(r, id, |v| tsl_combat::damage::effect_bonus_damage(v, me, None, 0, 1, u32::from(offhand)).is_err()).unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts<'a>(weapon: Option<Weapon>, strength: i8, has: &'a dyn Fn(u16) -> bool) -> Facts<'a> {
        Facts { weapon, strength, left_empty: true, offhand: false, has_feat: has, effects: None }
    }

    const SABER: Weapon = Weapon { dice: 2, die: 8, ranged: false, wield: 1, specialized: false };
    const STAFF: Weapon = Weapon { dice: 1, die: 10, ranged: false, wield: 3, specialized: false };
    const BLASTER: Weapon = Weapon { dice: 3, die: 6, ranged: true, wield: 1, specialized: false };

    #[test]
    fn bare_hands_are_one_to_four_plus_strength() {
        let none = |_| false;
        assert_eq!(range(&facts(None, 2, &none)), (3, 6));
        assert_eq!(range(&facts(None, -1, &none)), (1, 3));
        assert_eq!(range(&facts(None, -5, &none)), (1, 1), "both ends are raised to 1 (0x6b6e0x: `*param_4 < 1`)");
    }

    /// : the ladders are else-if chains from the top (0xd3 3 / 12, 0xd2 2 / 8, 0xd1 1 / 4)
    /// and (0xdb 8 / 32 down to 0xd4 1 / 4), the two apply one after the other.
    #[test]
    fn bare_hand_feats_add_the_top_step_of_each_ladder() {
        let both = |f: u16| matches!(f, 0xd1 | 0xd3 | 0xd5 | 0xd9);
        // 1d4 + 0: 1-4, + 3 / 12 (0xd3 beats 0xd1), + 6 / 24 (0xd9 beats 0xd5).
        assert_eq!(range(&facts(None, 0, &both)), (1 + 3 + 6, 4 + 12 + 24));
        let low = |f: u16| f == 0xd4;
        assert_eq!(range(&facts(None, 0, &low)), (2, 8));
    }

    /// : with the left hand empty a two-handed (3) or two-weapon-style (2)
    /// weapon takes the modifier one and a half times (`_ftol(+3 * 1.5)` = 4), a negative one
    /// as it is; a one-handed weapon takes it whole; the off hand half (`_ftol(3 * 0.5)` = 1
    /// `_ftol(-3 * 0.5)` = -1, truncation).
    #[test]
    fn strength_by_the_grip() {
        let none = |_| false;
        assert_eq!(range(&facts(Some(STAFF), 3, &none)), (1 + 4, 10 + 4));
        // A negative modifier as it is (1d10 - 3 is -2 to 7, the low end raised to 1).
        assert_eq!(range(&facts(Some(STAFF), -3, &none)), (1, 7));
        assert_eq!(range(&facts(Some(SABER), 3, &none)), (2 + 3, 16 + 3));
        let mut held = facts(Some(STAFF), 3, &none);
        held.left_empty = false;
        assert_eq!(range(&held), (1 + 3, 10 + 3), "a left hand holding something: the modifier whole");
        let mut off = facts(Some(SABER), 3, &none);
        off.offhand = true;
        assert_eq!(range(&off), (2 + 1, 16 + 1));
        off.strength = -3;
        assert_eq!(range(&off), (2 - 1, 16 - 1));
    }

    /// : the melee feats are 0x9b/0xae (+6), 0x9a/0xad (+4), 0x99/0xac (+2), the
    /// first group found; a ranged weapon has no modifier, takes 0x9b/0x9a/0x99 and then
    /// 0xf4 (+8), 0xf3 (+6), 0xf2 (+4), 0xf1 (+2), 0xf0 (+1); specialization adds 2 after both.
    #[test]
    fn weapon_feats_and_specialization() {
        let saber_feat = |f: u16| matches!(f, 0xad | 0x99);
        assert_eq!(range(&facts(Some(SABER), 0, &saber_feat)), (2 + 4, 16 + 4));
        let ranged = |f: u16| matches!(f, 0x9a | 0xf3 | 0xf0);
        assert_eq!(range(&facts(Some(BLASTER), 4, &ranged)), (3 + 4 + 6, 18 + 4 + 6), "no STR for a ranged weapon");
        let mut special = BLASTER;
        special.specialized = true;
        let none = |_| false;
        assert_eq!(range(&facts(Some(special), 0, &none)), (5, 20));
    }

    /// ..: the effects add `value + extra` to the low end
    /// and `value` to the high one.
    #[test]
    fn damage_effects_add_value_and_extra() {
        let none = |_| false;
        let mut f = facts(Some(SABER), 0, &none);
        f.effects = Some((3, 1));
        assert_eq!(range(&f), (2 + 4, 16 + 3));
    }

    #[test]
    fn cantina_brawler_doubles_positive_str_on_bare_fists_only() {
        let brawler = |f: u16| f == tsl_rules::combat::FEAT_CANTINA_BRAWLER;
        let brawler_and_echani = |f: u16| matches!(f, 0xd1) || f == tsl_rules::combat::FEAT_CANTINA_BRAWLER;
        let none = |_| false;

        // Bare fists with STR +3: 1-4 + 3 = (4, 7) normally; 1-4 + 6 = (7, 10) with Cantina Brawler.
        assert_eq!(range(&facts(None, 3, &none)), (4, 7));
        assert_eq!(range(&facts(None, 3, &brawler)), (7, 10));
        // Stacks cleanly with Echani Strike I (+1d4): (1 + 6 + 1, 4 + 6 + 4) = (8, 14).
        assert_eq!(range(&facts(None, 3, &brawler_and_echani)), (8, 14));
        // Zero and negative STR modifiers MUST NOT subtract twice!
        assert_eq!(range(&facts(None, 0, &brawler)), (1, 4));
        assert_eq!(range(&facts(None, -2, &brawler)), (1, 2));
        // Armed melee and ranged weapons receive ZERO bonus!
        assert_eq!(range(&facts(Some(SABER), 4, &brawler)), range(&facts(Some(SABER), 4, &none)));
        assert_eq!(range(&facts(Some(STAFF), 4, &brawler)), range(&facts(Some(STAFF), 4, &none)));
        assert_eq!(range(&facts(Some(BLASTER), 4, &brawler)), range(&facts(Some(BLASTER), 4, &none)));
    }
}
