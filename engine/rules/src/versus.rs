//! One creature against another (rules batch 2): CSWSCreatureStats::GetArmorClassVersus,
//! GetAttackModifierVersus and GetDamageBonus, which also note their parts in the attacker's
//! current attack (CSWSCombatAttackData) for the combat log, and their helpers: the weapon of
//! each kind of attack, damage flags, invisibility, total defense, the special attacks.

use crate::combat::{WIELD_DOUBLE, base_of, current_attack, has_lightsaber, held, is_lightsaber, relative_weapon_size, weapon_finesse};
use crate::dice;
use crate::effects::{attack_effects, attack_kind};
use crate::stats::{SLOT_ARMOR, SLOT_CREATURE_WEAPON, SLOT_LEFT, SLOT_RIGHT, ac_feat_mod, base_attack_bonus, class_level, class_slots, debilitated, dex_mod, feat_ladder, has_feat, slot_class_or_none, spell_known, weapon_focus, weapon_specialization};
use crate::tables::{class_natural_ac, multiplier_set, scaled_bonus};
use crate::*;

const EFFECT_AC_INCREASE: u16 = 48;
const EFFECT_AC_DECREASE: u16 = 49;
const EFFECT_INVISIBILITY: u16 = 47;
const EFFECT_STEALTH: u16 = 63;
const AC_DODGE: i32 = 0;
const AC_ARMOR: i32 = 2;
const AC_SHIELD: i32 = 3;
const AC_DEFLECTION: i32 = 4;
const DAMAGE_ALL: i32 = 0x4007;
/// The Force power known that adds the WIS modifier to armor class without armor.
const POWER_WIS_AC: i32 = 0xb3;
/// Classes whose levels above 3 make the total defense stance +6 instead of +4.
const STANCE_CLASSES: [u8; 4] = [5, 13, 16, 2];
/// The round state of total defense.
const ROUND_STATE_TOTAL_DEFENSE: u8 = 0xd;
/// Inventory slots of the three equipped "weapons" a creature without hand weapons may have.
const SLOTS_OTHER_WEAPONS: [u32; 3] = [0x4000, 0x8000, 0x1_0000];

/// CSWSCombatRound::GetWeaponAttackType: main hand (1) or unarmed (7) normally; off
/// hand (2) with an off-hand attack; 6 (8 unarmed) for extra attacks; 3 for a creature with
/// only other weapons and one in slot 0x4000; else 0.
pub fn weapon_attack_type<W: World + ?Sized>(w: &W, round: W::Round) -> Answer<u32> {
    let creature = w.round_creature(round).need()?;
    // : no hand weapons, but one of the other weapons.
    let other_weapons = if held(w, creature, SLOT_RIGHT)?.is_some() || held(w, creature, SLOT_LEFT)?.is_some() {
        false
    } else {
        let mut any = false;
        for slot in SLOTS_OTHER_WEAPONS {
            if held(w, creature, slot)?.is_some() {
                any = true;
                break;
            }
        }
        any
    };
    let offhand = w.round_field(round, RoundField::Offhand) as i32 != 0;
    let extra = if w.round_field(round, RoundField::ExtraAttacks) as i32 == 0 && (w.round_field(round, RoundField::OtherExtraAttacks) as i32).min(2) == 0 {
        false
    } else {
        w.round_field(round, RoundField::CurrentAttack) as u8 as i32 + 1 > w.round_field(round, RoundField::AttackCount) as i32
    };
    Ok(if !other_weapons && !offhand && !extra {
        if held(w, creature, SLOT_RIGHT)?.is_none() { 7 } else { 1 }
    } else if !other_weapons && offhand {
        2
    } else if !other_weapons && extra {
        if held(w, creature, SLOT_RIGHT)?.is_none() { 8 } else { 6 }
    } else if other_weapons && held(w, creature, SLOTS_OTHER_WEAPONS[0])?.is_some() {
        3
    } else {
        0
    })
}

/// CSWSCombatRound::GetCurrentAttackWeapon(kind): the weapon an attack of this kind
/// uses (0: by GetWeaponAttackType; 1/6 right hand; 2 the left unless the right one is
/// double; 3-5 the slots 0x4000, 0x8000, 0x10000; 7/8 the creature's own weapon).
pub fn current_attack_weapon<W: World + ?Sized>(w: &W, round: W::Round, kind: u32) -> Answer<Option<W::Item>> {
    let creature = w.round_creature(round).need()?;
    let kind = if kind == 0 { weapon_attack_type(w, round)? } else { kind };
    match kind {
        1 | 6 => held(w, creature, SLOT_RIGHT),
        2 => {
            let right = held(w, creature, SLOT_RIGHT)?;
            if right.is_some() && w.base_field(base_of(w, right)?, BaseItemField::WieldType) as u8 == WIELD_DOUBLE { Ok(right) } else { held(w, creature, SLOT_LEFT) }
        }
        3 => held(w, creature, 0x4000),
        4 => held(w, creature, 0x8000),
        5 => held(w, creature, 0x1_0000),
        7 | 8 => held(w, creature, SLOT_CREATURE_WEAPON),
        _ => Ok(None),
    }
}

/// CSWSCreature::GetDamageFlags: the current attack's weapon's damage flags (its
/// base item's, 1 if none), 1 without a weapon.
pub fn damage_flags<W: World + ?Sized>(w: &W, c: W::Creature) -> Answer<u32> {
    let attack = current_attack(w, c)?;
    let round = w.combat_round(c).need()?;
    let Some(weapon) = current_attack_weapon(w, round, w.attack_kind(attack) as u32)? else { return Ok(1) };
    item_damage_flags(w, weapon)
}

/// CSWSItem::GetDamageFlags: its base item's damage flags, 1 for none.
pub fn item_damage_flags<W: World + ?Sized>(w: &W, item: W::Item) -> Answer<u32> {
    let flags = w.item_base(item)?.map_or(0, |base| w.base_field(base, BaseItemField::DamageFlags));
    Ok(if flags == 0 { 1 } else { flags })
}

/// CSWSCreature::GetInvisible(defender) on the attacker: whether an invisibility
/// effect of the attacker's (for the defender's race or any, and its alignment or any) hides it
/// from the defender, unless the defender sees that kind (flags 1/4 for kinds 1 and 4, 2/4 for
/// kind 2). Reaching a stealth effect (type 63) is left to the game: it rolls a save and
/// updates the visible list.
pub fn invisible<W: World + ?Sized>(w: &W, attacker: W::Creature, defender_object: W::Object) -> Answer<bool> {
    let Some(defender) = w.object_creature(defender_object)? else { return Ok(false) };
    let any_race = w.race_count()? as i32;
    let defender_stats = w.creature_stats(defender);
    let attacker_stats = w.creature_stats(attacker);
    let (Some(defender_stats), Some(attacker_stats)) = (defender_stats, attacker_stats) else { return Err(Left) };
    let race = w.race(defender_stats) as i32;
    let alignment = alignment_group(w.alignment(defender_stats));
    let sees = w.sight_and_armor_flags(defender);
    let mut i = w.first_effect(attacker_stats, EffectGroup::Invisibility) as i32;
    while i < w.effect_count(attacker) {
        let effect = w.effect(attacker, i as usize);
        let kind = w.effect_type(effect);
        if kind > EFFECT_STEALTH {
            break;
        }
        let int = |n: usize| w.effect_int(effect, n);
        if kind == EFFECT_INVISIBILITY {
            if (race == int(1) || any_race == int(1)) && (alignment == int(3) || int(3) == 0) {
                let seen = match int(0) {
                    1 | 4 => sees & 1 != 0 || sees & 4 != 0,
                    2 => sees & 2 != 0 || sees & 4 != 0,
                    _ => false,
                };
                return Ok(!seen);
            }
        } else if kind == EFFECT_STEALTH {
            let seen = sees & 4 != 0 || w.visible_entry(defender, w.creature_id(attacker))?.is_some_and(|e| w.visible_seen(e));
            return Ok(!seen);
        }
        i += 1;
    }
    Ok(false)
}

/// : in total defense - its state byte is 0, or its round is in state
/// 0xd.
pub fn total_defense<W: World + ?Sized>(w: &W, c: W::Creature) -> bool {
    if w.state_flag(c) == 0 {
        return true;
    }
    w.combat_round(c).is_some_and(|round| w.round_field(round, RoundField::State) as u8 == ROUND_STATE_TOTAL_DEFENSE)
}

/// CSWSCreatureStats::GetArmorClassVersus(attacker, touch): 10 + natural armor
/// class (the classes' tables, ArmorMult for scaled creatures) + unless touch the natural
/// armor and shield parts the stats keep + (seen by the defender and not invisible to it) the
/// dodge bonus (at most 10) and DEX modifier with armor (invisible: only a negative one) + AC
/// effects that don't apply to everyone (dodge, deflection; armor and shield only for touch) +
/// total defense (+4, +6 with 4 levels in classes 2, 5, 13 or 16) + lightsaber forms + WIS
/// without armor (power 0xb3) + empty-hand feats, -4 debilitated. Notes the parts in the
/// attacker's current attack. Left while the combat debug log is on.
pub fn armor_class_versus<W: World + ?Sized>(w: &mut W, s: W::Stats, attacker: W::Creature, touch: bool) -> Answer<u16> {
    if w.combat_debug_log() {
        return Err(Left);
    }
    let attack = current_attack(w, attacker)?;
    w.rules()?;
    let defender = w.stats_creature(s).need()?;
    w.may_write_notes(attack, NoteRange::ArmorClass);

    let mut natural = 0i32;
    for (slot, class) in class_slots(w, s).collect::<Vec<_>>() {
        let def = w.class(class)?.need()?;
        natural += class_natural_ac(w, def, class_level(w, s, slot, false) as i32)? as i32;
    }
    if let Some(set) = multiplier_set(w, defender) {
        natural = natural.wrapping_add(scaled_bonus(w, defender, set, b"ArmorMult")?);
    }
    w.set_note(attack, Note::AcNatural, natural as u8 as u32);
    let mut ac = 10i32.wrapping_add(natural);

    let part = |w: &W, p: AcPart| w.ac_part(s, p) as i32;
    let (mut natural_bonus, mut armor, mut shield) = (0, 0, 0);
    if !touch {
        natural_bonus = (part(w, AcPart::NaturalBonus) - part(w, AcPart::NaturalPenalty) + part(w, AcPart::NaturalAc)) as i8 as i32;
        armor = (part(w, AcPart::Armor) + (part(w, AcPart::ArmorBonus) - part(w, AcPart::ArmorPenalty))) as i8 as i32;
        shield = (part(w, AcPart::Shield) + (part(w, AcPart::ShieldBonus) - part(w, AcPart::ShieldPenalty))) as i8 as i32;
    }
    ac = ac.wrapping_add(natural_bonus + armor + shield);
    w.set_note(attack, Note::AcArmor, armor as u8 as u32);
    w.set_note(attack, Note::AcNaturalBonus, natural_bonus as u8 as u32);

    // DEX and dodge: only for a defender that sees the attacker.
    let (mut dex, mut dodge) = (0i32, 0i32);
    let defender_object = w.creature_object(defender)?.need()?;
    if !invisible(w, attacker, defender_object)? {
        let entry = w.visible_entry(defender, w.creature_id(attacker))?;
        if entry.is_some_and(|e| w.visible_seen(e)) {
            dodge = (part(w, AcPart::DodgeBonus) - part(w, AcPart::DodgePenalty)).min(10) as i8 as i32;
            dex = dex_mod(w, s, true)? as i8 as i32;
        }
    } else {
        let with_armor = dex_mod(w, s, true)? as i8 as i32;
        if with_armor < 0 {
            dex = with_armor;
        }
    }
    let dex_plain = dex_mod(w, s, false)? as i8 as i32;
    ac = ac.wrapping_add(dex + dodge);
    w.set_note(attack, Note::AcDex, dex as u8 as u32);
    w.set_note(attack, Note::AcDexModifier, dex_plain as u8 as u32);

    // AC effects that don't apply against everyone alike.
    let any_race = w.race_count()? as i32;
    let attacker_stats = w.creature_stats(attacker).need()?;
    let group = alignment_group(w.alignment(attacker_stats));
    let race = w.race(attacker_stats) as i32;
    let flags = damage_flags(w, attacker)?;
    let mut dodge_effects = 0i32;
    let base_armor_up = part(w, AcPart::ArmorBonus);
    let base_armor_down = part(w, AcPart::ArmorPenalty);
    let base_shield_up = part(w, AcPart::ShieldBonus);
    let base_shield_down = part(w, AcPart::ShieldPenalty);
    let (mut armor_up, mut shield_up, mut deflection_up) = (base_armor_up, base_shield_up, part(w, AcPart::Deflection));
    let (mut armor_down, mut shield_down, mut deflection_down) = (base_armor_down, base_shield_down, part(w, AcPart::DeflectionPenalty));
    if w.effect_count(defender) > 0 {
        let mut i = w.first_effect(s, EffectGroup::ArmorClass) as i32;
        while i < w.effect_count(defender) {
            let effect = w.effect(defender, i as usize);
            let kind = w.effect_type(effect);
            if kind != EFFECT_AC_INCREASE && kind != EFFECT_AC_DECREASE {
                break;
            }
            i += 1;
            let int = |n: usize| w.effect_int(effect, n);
            let (which, amount, against, alignment, damage) = (int(0), int(1), int(2), int(4), int(5));
            if against == any_race && alignment == 0 && damage == DAMAGE_ALL {
                continue;
            }
            let race_ok = against == any_race || against == race;
            let alignment_ok = alignment == 0 || alignment == group;
            let damage_ok = damage == DAMAGE_ALL || (damage & flags as i32) != 0;
            if !(race_ok && alignment_ok && damage_ok) {
                continue;
            }
            let up = kind == EFFECT_AC_INCREASE;
            if which == AC_DODGE {
                dodge_effects = if up { dodge_effects.wrapping_add(amount) } else { dodge_effects.wrapping_sub(amount) };
            }
            // Natural effects (1) are counted for the log only (which isn't kept here).
            if !touch && which == AC_ARMOR {
                let best = if up { &mut armor_up } else { &mut armor_down };
                *best = (*best).max(amount);
            }
            if !touch && which == AC_SHIELD {
                let best = if up { &mut shield_up } else { &mut shield_down };
                *best = (*best).max(amount);
            }
            if which == AC_DEFLECTION {
                let best = if up { &mut deflection_up } else { &mut deflection_down };
                *best = (*best).max(amount);
            }
        }
    }

    let mut stance = 0;
    if total_defense(w, defender) {
        let trained = (0u8..2).any(|slot| STANCE_CLASSES.contains(&slot_class_or_none(w, s, slot)) && class_level(w, s, slot, true) >= 4);
        stance = if trained { 6 } else { 4 };
    }

    let mut form = 0;
    if has_lightsaber(w, defender)? {
        let id = w.creature_id(attacker);
        let targeted = id == w.attempted_attack_target(defender) || id == w.attack_target(defender);
        form = match w.active_form(defender) {
            0x102 if !targeted => 3,
            0x104 if targeted => 2,
            0x105 => {
                if targeted {
                    3
                } else {
                    -2
                }
            }
            0x106 if targeted => -5,
            0x107 => 1,
            0x108 => {
                if targeted {
                    -2
                } else {
                    -4
                }
            }
            _ => 0,
        };
    }

    let others = dodge_effects.wrapping_add(deflection_up).wrapping_sub(deflection_down).wrapping_add(stance).wrapping_add(form);
    ac = ac.wrapping_add(others);
    let mut noted = (dodge as u8 as i8 as i32).wrapping_add(others) as u8;
    if spell_known(w, s, 0, POWER_WIS_AC) {
        let wis = w.ability_modifier(s, Ability::Wis) as i32;
        let applies = match held(w, defender, SLOT_ARMOR)? {
            Some(armor_item) => w.item_base(armor_item)?.is_some_and(|base| w.base_field(base, BaseItemField::ArmorClass) as u8 == 0) && wis > 0,
            None => wis > 0,
        };
        if applies {
            ac = ac.wrapping_add(wis);
            noted = (noted as i8 as i32 + wis) as u8;
        }
    }
    w.set_note(attack, Note::AcDodge, noted as u32);
    if !touch {
        ac = ac
            .wrapping_add(armor_up.wrapping_sub(base_armor_up))
            .wrapping_sub(armor_down.wrapping_sub(base_armor_down))
            .wrapping_add(shield_up.wrapping_sub(base_shield_up))
            .wrapping_sub(shield_down.wrapping_sub(base_shield_down));
    }
    let feats = ac_feat_mod(w, s)? as i8 as i32;
    w.set_note(attack, Note::AcFeats, feats as u8 as u32);
    ac = ac.wrapping_add(feats);
    if debilitated(w, defender, true)? {
        ac = ac.wrapping_sub(4);
        w.set_note(attack, Note::AcDebilitated, 0xfc);
    }
    Ok(ac as u16)
}

// --- GetAttackModifierVersus ----------------------------------------------------------------------

/// OBJECT_INVALID.
const INVALID_OBJECT: u32 = 0x7f00_0000;
/// The party table's NPCs.
const PARTY_NPCS: u32 = 12;
/// The Force powers of a target's party that lower attacks against it (dark side: alignment
/// up to 40), and of the attacker's that raise its attacks (light side: 60 up).
const AURA_AGAINST: [(i32, i32); 2] = [(0x95, -2), (0x92, -1)];
const AURA_FOR: [(i32, i32); 2] = [(0xac, 2), (0xa9, 1)];
/// CSWSItem fields two special attacks check.
const ITEM_SPECIAL_A: u8 = 0;
const ITEM_SPECIAL_B: u8 = 1;

/// The party NPCs in the party that have an object (CSWPartyTable::GetIsNPCAvailable
/// GetNPCObject(i, 0, 1) - which only makes the object when its second argument
/// is set), as creatures (None for an id that isn't one).
fn party_npc_creatures<W: World + ?Sized>(w: &W) -> Answer<Vec<Option<W::Creature>>> {
    let count = w.party_count()?;
    let mut out = Vec::new();
    for npc in 0..PARTY_NPCS {
        if w.npc_available(npc) == 0 {
            continue;
        }
        if !(0..count.max(0) as usize).any(|j| w.party_member_npc(j) == npc) {
            continue;
        }
        let id = w.npc_object(npc);
        if id == INVALID_OBJECT {
            continue;
        }
        out.push(w.creature_by_id(id)?);
    }
    Ok(out)
}

/// An aura of a party: the creature's own power (when it's a PC), then each party NPC's in
/// turn - the first power of the pair known with the alignment on the right side ends the
/// search; the second one counts but the search goes on.
fn party_aura<W: World + ?Sized>(w: &W, own_stats: W::Stats, own_is_pc: bool, powers: [(i32, i32); 2], side: impl Fn(i16) -> bool) -> Answer<(i32, i32)> {
    let has = |stats: W::Stats, power: i32| spell_known(w, stats, 0, power) && side(w.alignment(stats));
    let mut found = (0, 0);
    if own_is_pc {
        if has(own_stats, powers[0].0) {
            return Ok(powers[0]);
        }
        if has(own_stats, powers[1].0) {
            found = powers[1];
        }
    }
    for creature in party_npc_creatures(w)? {
        let Some(creature) = creature else { continue };
        let stats = w.creature_stats(creature).need()?;
        if has(stats, powers[0].0) {
            return Ok(powers[0]);
        }
        if has(stats, powers[1].0) {
            found = powers[1];
        }
    }
    Ok(found)
}

/// : the special attack's attack modifier, some by a field of the
/// weapon (GetCurrentAttackWeapon(0)).
pub fn special_attack_modifier<W: World + ?Sized>(w: &W, c: W::Creature) -> Answer<i32> {
    let attack = current_attack(w, c)?;
    let weapon_field = |which: u8| -> Answer<i32> {
        let round = w.combat_round(c).need()?;
        let weapon = current_attack_weapon(w, round, 0)?;
        Ok(weapon.is_some_and(|item| w.item_special(item, which) != 0) as i32)
    };
    Ok(match w.attack_special(attack) {
        0xb => -4,
        0x11 | 0x12 | 0x1c | 0x1d | 0x52 | 0x53 => -3,
        0x14 | 0x1f | 0x4d => 4 * weapon_field(ITEM_SPECIAL_B)?,
        0x1a => -1 + weapon_field(ITEM_SPECIAL_A)?,
        0x1e => -4 + weapon_field(ITEM_SPECIAL_A)?,
        0x5b => -2,
        0x5c => -2 + weapon_field(ITEM_SPECIAL_A)?,
        0x66 => 2,
        0x67 => 4,
        _ => 0,
    })
}

pub fn special_damage_bonus<W: World + ?Sized>(w: &W, c: W::Creature) -> Answer<i32> {
    Ok(match w.attack_special(current_attack(w, c)?) {
        0x11 | 0x12 => 7,
        0x1c | 0x1d => 3,
        0x52 | 0x53 => 12,
        0x66 => 2,
        0x67 => 4,
        _ => 0,
    })
}

fn added<W: CombatRounds + ?Sized>(w: &W, attack: W::Attack, note: Note, delta: i32, signed: bool) -> u32 {
    let old = w.note(attack, note);
    let old = if signed { old as i8 as i32 } else { old as i32 };
    old.wrapping_add(delta) as u8 as u32
}

/// The two-weapon part: (penalty, size bonus, feat bonus, feat) for the main hand (kind 1)
/// or the off hand (kind 2) with a second weapon.
fn two_weapon_parts<W: World + ?Sized>(w: &W, s: W::Stats, c: W::Creature, kind: u32, other: Option<W::Item>) -> Answer<(i32, i32, i32, i32)> {
    let (mut penalty, mut size_bonus, mut feat_bonus, mut feat) = (0, 0, 0, 0);
    if kind == 1 && other.is_some() && w.base_field(base_of(w, other)?, BaseItemField::TwoWeapon) as u8 != 0 {
        penalty = -6;
        if relative_weapon_size(w, c, other)? == -1 || w.base_field(base_of(w, other)?, BaseItemField::WieldType) as u8 == 3 {
            size_bonus = 2;
        }
        if has_feat(w, s, 0x55) {
            (feat_bonus, feat) = (4, 0x55);
        } else if has_feat(w, s, 9) {
            (feat_bonus, feat) = (2, 9);
        }
        if has_feat(w, s, 0xa1) {
            (feat_bonus, feat) = (feat_bonus + 2, 0xa1);
        } else if has_feat(w, s, 0xa0) {
            (feat_bonus, feat) = (feat_bonus + 2, 0xa0);
        } else if has_feat(w, s, 0x9f) {
            (feat_bonus, feat) = (feat_bonus + 1, 0x9f);
        }
    } else if kind == 2 && other.is_some() {
        penalty = -10;
        if has_feat(w, s, 0x55) {
            (feat_bonus, feat) = (8, 0x55);
        } else if has_feat(w, s, 9) {
            (feat_bonus, feat) = (6, 9);
        } else if has_feat(w, s, 3) {
            (feat_bonus, feat) = (4, 3);
        }
        if has_feat(w, s, 0xa1) {
            (feat_bonus, feat) = (feat_bonus + 1, 0xa1);
        } else if has_feat(w, s, 0xa0) {
            feat = 0xa0;
        } else if has_feat(w, s, 0x9f) {
            feat = 0x9f;
        }
    }
    Ok((penalty, size_bonus, feat_bonus, feat))
}

/// CSWSCreatureStats::GetAttackModifierVersus(target): the attacker's attack bonus
/// against a target, noting each part in its current attack: base attack bonus (counting
/// off-hand attacks in the round), two-weapon penalties, the special attack's modifier
/// empty-hand feats, point blank (ranged, within 5 m), +6 in melee against a ranged weapon
/// (less the target's point blank feats), party feats 0xbe-0xc0 when a party mate attempts to
/// attack the same target, DEX (ranged or finesse) or STR, weapon focus and lightsaber feats
/// ranged feats, the target's party's dark aura and the attacker's party's light aura
/// lightsaber forms, the attack effects against the target, and for a party NPC the PC's CHA
/// modifier. Left while the combat debug log is on.
pub fn attack_modifier_versus<W: World + ?Sized>(w: &mut W, s: W::Stats, target: Option<W::Creature>) -> Answer<i32> {
    if w.combat_debug_log() {
        return Err(Left);
    }
    let creature = w.stats_creature(s).need()?;
    let attack = current_attack(w, creature)?;
    let round = w.combat_round(creature).need()?;
    w.may_write_notes(attack, NoteRange::AttackModifierA);
    w.may_write_notes(attack, NoteRange::AttackModifierB);
    let ranged = w.attack_ranged(attack) != 0;
    let kind = w.attack_kind(attack) as u32;
    let weapon = current_attack_weapon(w, round, kind)?;

    let bab = base_attack_bonus(w, s)? as i32;
    if kind == 2 {
        w.may_write_offhand_attacks(round);
        let counted = w.round_field(round, RoundField::OffhandAttacks).wrapping_add(1);
        w.set_offhand_attacks(round, counted);
    }
    let mut total = bab;
    w.set_note(attack, Note::BaseAttack, bab as u8 as u32);

    // Two weapons: the left hand's, or a double-bladed right one.
    let mut other = held(w, creature, SLOT_LEFT)?;
    if other.is_none() {
        other = held(w, creature, SLOT_RIGHT)?;
        if let Some(item) = other
            && w.item_base(item)?.is_some_and(|base| w.base_field(base, BaseItemField::WieldType) as u8 != 3)
        {
            other = None;
        }
    }
    if kind == 1 || kind == 2 {
        w.set_note(attack, Note::Offhand, (kind == 2) as u32);
    }
    let (penalty, size_bonus, feat_bonus, feat) = two_weapon_parts(w, s, creature, kind, other)?;
    total = total.wrapping_add(penalty + size_bonus + feat_bonus);
    w.set_note(attack, Note::TwoWeaponPenalty, penalty as u8 as u32);
    w.set_note(attack, Note::TwoWeaponSize, size_bonus as u8 as u32);
    w.set_note(attack, Note::TwoWeaponFeatBonus, feat_bonus as u8 as u32);
    w.set_note(attack, Note::TwoWeaponFeat, feat as u8 as u32);

    let special = special_attack_modifier(w, creature)?;
    total = total.wrapping_add(special);
    w.set_note(attack, Note::Special, special as u8 as u32);

    // Empty hands (or one light weapon).
    let (right, left) = (held(w, creature, SLOT_RIGHT)?, held(w, creature, SLOT_LEFT)?);
    let empty = match (right, left) {
        (Some(right), None) => w.item_base(right)?.is_some_and(|base| matches!(w.base_field(base, BaseItemField::WieldType) as u8, 2 | 4)),
        (right, left) => right.is_none() && left.is_none(),
    };
    let (mut empty_bonus, mut empty_feat) = (0i32, 0i32);
    if empty && let Some(&(f, b)) = [(0x73u16, 3), (0x72, 2), (0x71, 1)].iter().find(|(f, _)| has_feat(w, s, *f)) {
        (empty_bonus, empty_feat) = (b, f as i32);
    }
    total = total.wrapping_add(empty_bonus);
    w.set_note(attack, Note::EmptyHandBonus, empty_bonus as u8 as u32);
    w.set_note(attack, Note::EmptyHandFeat, empty_feat as u8 as u32);

    // Point blank: ranged, within 5 m (the squared distance as a float, against 25).
    let mut point_blank = 0;
    if ranged && let Some(target) = target {
        let (a, b) = (w.position(creature), w.position(target));
        let d: [f64; 3] = std::array::from_fn(|i| ((a[i] as f64 - b[i] as f64) as f32) as f64);
        let squared = ((d[0] * d[0] + d[1] * d[1]) + d[2] * d[2]) as f32;
        if squared <= (5.0f64 * 5.0f64) as f32 {
            let own = w.creature_stats(creature).need()?;
            point_blank = has_feat(w, own, 0x8b) as i32 + has_feat(w, own, 0x8c) as i32;
        }
    }
    total = total.wrapping_add(point_blank);
    w.set_note(attack, Note::PointBlank, point_blank as u8 as u32);

    // In melee against someone holding a ranged weapon.
    let mut against_ranged = 0;
    if !ranged
        && let Some(target) = target
        && let Some(theirs) = held(w, target, SLOT_RIGHT)?
    {
        let base = w.item_base(theirs)?.need()?;
        if w.base_field(base, BaseItemField::Ranged) as u8 > 0 {
            let their_stats = w.creature_stats(target).need()?;
            against_ranged = 6 - 2 * (has_feat(w, their_stats, 0x8b) as i32 + has_feat(w, their_stats, 0x8c) as i32);
        }
    }
    total = total.wrapping_add(against_ranged);
    w.set_note(attack, Note::AgainstRanged, against_ranged as u8 as u32);

    // Party feats: a party member (0xbe), or anyone (0xbf, 0xc0), whose party mate attempts
    // to attack the same target.
    let party_member = w.party_member(creature) != 0;
    let mut party_bonus = 0;
    if (party_member && has_feat(w, s, 0xbe)) || has_feat(w, s, 0xbf) || has_feat(w, s, 0xc0) {
        let count = w.client_party_count()?;
        let own_id = w.creature_id(creature);
        for i in 0..count.max(0) as usize {
            let client_id = w.client_party_id(i);
            let id = if client_id == INVALID_OBJECT { INVALID_OBJECT } else { client_id & 0x7fff_ffff };
            if id == own_id {
                continue;
            }
            let mate = w.creature_by_id(id)?;
            let (Some(mate), Some(target)) = (mate, target) else { continue };
            if w.attempted_attack_target(mate) != w.creature_id(target) {
                continue;
            }
            party_bonus = 2 * [0xbe, 0xbf, 0xc0].iter().filter(|&&f| has_feat(w, s, f)).count() as i32;
            break;
        }
    }
    total = total.wrapping_add(party_bonus);
    w.set_note(attack, Note::PartyFeats, party_bonus as u8 as u32);

    // DEX (ranged, or finesse) or STR.
    let (mut dex, mut strength) = (0i32, 0i32);
    if ranged || weapon_finesse(w, s, weapon)? {
        dex = dex_mod(w, s, false)? as i8 as i32;
    } else {
        strength = w.ability_modifier(s, Ability::Str) as i32;
    }
    total = total.wrapping_add(dex + strength);
    w.set_note(attack, Note::Strength, strength as u8 as u32);
    w.set_note(attack, Note::Dexterity, dex as u8 as u32);

    // Weapon focus and lightsaber feats.
    let focus = weapon_focus(w, s, weapon)? as i32;
    let saber = if weapon.is_some_and(|item| is_lightsaber(w, item)) { feat_ladder(w, s, [0x9e, 0x9d, 0x9c]) } else { 0 };
    total = total.wrapping_add(focus + saber);
    w.set_note(attack, Note::FocusAndSaber, (focus as u8 as i8 as i32 + saber) as u8 as u32);

    // Ranged feats.
    let (mut ranged_feat, mut ranged_bonus) = (0i32, 0i32);
    if w.attack_ranged(attack) != 0
        && let Some(&(f, b)) = crate::combat::RANGED_ATTACK_FEATS.iter().find(|(f, _)| has_feat(w, s, *f))
    {
        (ranged_feat, ranged_bonus) = (f as i32, b);
    }
    total = total.wrapping_add(ranged_bonus);
    w.set_note(attack, Note::RangedFeat, ranged_feat as u8 as u32);
    let noted = added(w, attack, Note::RangedBonus, ranged_bonus, true);
    w.set_note(attack, Note::RangedBonus, noted);

    // The target's party's dark aura.
    let (mut aura_power, mut aura) = (0i32, 0i32);
    if let Some(target) = target
        && w.party_member(target) != 0
    {
        let their_stats = w.creature_stats(target).need()?;
        (aura_power, aura) = party_aura(w, their_stats, w.is_pc(their_stats) != 0, AURA_AGAINST, |a| a <= 40)?;
    }
    total = total.wrapping_add(aura);
    let noted = added(w, attack, Note::AuraAgainstPower, aura_power, false);
    w.set_note(attack, Note::AuraAgainstPower, noted);
    let noted = added(w, attack, Note::AuraAgainst, aura, true);
    w.set_note(attack, Note::AuraAgainst, noted);

    // The attacker's party's light aura.
    let (mut own_power, mut own_aura) = (0i32, 0i32);
    if party_member {
        (own_power, own_aura) = party_aura(w, s, w.is_pc(s) != 0, AURA_FOR, |a| a >= 60)?;
    }
    total = total.wrapping_add(own_aura);
    w.set_note(attack, Note::AuraForPower, own_power as u8 as u32);
    let noted = added(w, attack, Note::AuraFor, own_aura, true);
    w.set_note(attack, Note::AuraFor, noted);

    // Lightsaber forms.
    let (mut form, mut form_bonus) = (0i32, 0i32);
    if has_lightsaber(w, creature)? {
        match w.active_form(creature) {
            0x102 => (form_bonus, form) = (1, 0x102),
            0x103 => {
                if let Some(target) = target
                    && has_lightsaber(w, target)?
                {
                    (form_bonus, form) = (3, 0x103);
                }
            }
            0x106 => (form_bonus, form) = (2, 0x106),
            0x107 => (form_bonus, form) = (1, 0x107),
            _ => {}
        }
    }
    total = total.wrapping_add(form_bonus);
    w.set_note(attack, Note::Form, form as u32);
    let noted = added(w, attack, Note::FormBonus, form_bonus, true);
    w.set_note(attack, Note::FormBonus, noted);

    // Attack effects against the target (as its AsSWSObject).
    let versus = match target {
        Some(target) => w.creature_object(target)?,
        None => None,
    };
    let effects = attack_effects(w, creature, versus, attack_kind(w, creature, false, false)?)?;
    total = total.wrapping_add(effects);
    w.set_note(attack, Note::Effects, effects as u8 as u32);

    // A party NPC: the CHA modifier of the client party's (last) PC.
    let mut leader = 0;
    if party_member && w.is_pc(s) == 0 {
        let count = w.client_party_count()?;
        for i in 0..count.max(0) as usize {
            let character = w.client_party_creature(i)?;
            let theirs = w.creature_stats(character).need()?;
            if w.is_pc(theirs) != 0 {
                leader = w.ability_modifier(theirs, Ability::Cha) as i32;
            }
        }
    }
    total = total.wrapping_add(leader);
    let noted = added(w, attack, Note::LeaderCharisma, leader, true);
    w.set_note(attack, Note::LeaderCharisma, noted);
    let tactical_insight = crate::combat::tactical_insight_attack_bonus(
        has_feat(w, s, crate::combat::FEAT_TACTICAL_INSIGHT),
        w.ability_modifier(s, Ability::Int) as i32,
    );
    total = total.wrapping_add(tactical_insight);
    Ok(total)
}

// --- GetDamageBonus ------------------------------------------------------------------------------

/// Unarmed damage feats: 1-3d4 and 1-8d4.
const UNARMED_DICE: [&[(u16, u8)]; 2] = [
    &[(0xd3, 3), (0xd2, 2), (0xd1, 1)],
    &[(0xdb, 8), (0xda, 7), (0xd9, 6), (0xd8, 5), (0xd7, 4), (0xd6, 3), (0xd5, 2), (0xd4, 1)],
];

/// CSWSCreatureStats::GetDamageBonus(target, off hand, -): the damage bonus of the
/// current attack, as a byte - stance (+3/+7), the special attack's bonus, the damage feats
/// (ranged: +6/+4/+2 and +8..+1; melee: +6/+4/+2 by either feat of a pair), the stats' flat
/// bonus, +3 in form 0x103 with a lightsaber, and unarmed: 1-3d4 and 1-8d4 by feats. It notes
/// the STR damage (halved positive off hand, 1.5 times two-handed, 0 ranged - not added here)
/// and weapon specialization (+2, not added either) in the attack. Left while the combat debug
/// log is on.
pub fn damage_bonus<W: World + ?Sized>(w: &mut W, s: W::Stats, offhand: bool) -> Answer<u8> {
    if w.combat_debug_log() {
        return Err(Left);
    }
    let creature = w.stats_creature(s).need()?;
    let attack = current_attack(w, creature)?;
    let round = w.combat_round(creature).need()?;
    w.may_write_notes(attack, NoteRange::Damage);
    let ranged = w.attack_ranged(attack) != 0;
    let kind = w.attack_kind(attack) as u32;
    let weapon = current_attack_weapon(w, round, kind)?;

    let strength = w.ability_modifier(s, Ability::Str) as i32;
    let mut noted = if offhand {
        if strength > 0 { ftol(strength as f64 * 0.5) } else { strength }
    } else {
        let right = held(w, creature, SLOT_RIGHT)?;
        let right_base = match right {
            Some(item) => w.item_base(item)?,
            None => None,
        };
        let left = held(w, creature, SLOT_LEFT)?;
        if ranged {
            0
        } else if right.is_some() && left.is_none() {
            let base = right_base.need()?;
            if matches!(w.base_field(base, BaseItemField::WieldType) as u8, 3 | 2) {
                if strength > 0 { ftol(strength as f64 * 1.5) } else { strength }
            } else {
                strength
            }
        } else {
            strength
        }
    };
    let effective_kind = if kind == 0 { weapon_attack_type(w, round)? } else { kind };
    let unarmed_weapon = match weapon {
        None => true,
        Some(item) => w.item_base(item)?.is_some_and(|b| matches!(w.base_field(b, BaseItemField::ItemType) as u8, 0x13 | 0x14)),
    };
    let is_unarmed = !ranged && !offhand && matches!(effective_kind, 7 | 8) && unarmed_weapon;
    let brawler_extra = crate::combat::cantina_brawler_extra_str_damage(
        has_feat(w, s, crate::combat::FEAT_CANTINA_BRAWLER),
        is_unarmed,
        strength,
    );
    if brawler_extra > 0 {
        noted = noted.saturating_add(brawler_extra).min(i8::MAX as i32);
    }
    w.set_note(attack, Note::DamageStrength, noted as u8 as u32);

    let mut total = match w.stance(creature) {
        2 => 3,
        3 => 7,
        _ => 0,
    };
    let specialization = if weapon_specialization(w, s, weapon)? { 2 } else { 0 };
    w.set_note(attack, Note::DamageSpecialization, specialization);
    total += special_damage_bonus(w, creature)?;
    if w.attack_ranged(attack) != 0 {
        total += crate::stats::first_feat(w, s, &crate::combat::DAMAGE_FEATS);
        total += crate::stats::first_feat(w, s, &crate::combat::RANGED_DAMAGE_FEATS);
    } else {
        total += crate::combat::first_feat_pair(w, s, &crate::combat::MELEE_DAMAGE_FEATS);
    }
    let flat = w.flat_damage_bonus(s) as i32;
    if flat != -1 {
        total = total.wrapping_add(flat);
    }
    if has_lightsaber(w, creature)? && w.active_form(creature) == 0x103 {
        total += 3;
    }
    if kind == 7 || kind == 8 {
        let before = w.rand_seed()?;
        let mut seed = before;
        for ladder in UNARMED_DICE {
            if let Some(&(_, count)) = ladder.iter().find(|(f, _)| has_feat(w, s, *f)) {
                let (next, rolled) = dice::roll(seed, count, 4);
                seed = next;
                total = total.wrapping_add(rolled as i32);
            }
        }
        w.may_write_rand_seed();
        if seed != before {
            w.set_rand_seed(seed);
        }
    }
    Ok(total as u8)
}

