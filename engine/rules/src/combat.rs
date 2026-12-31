//! Weapons (rules batch 2): the combat round's current attack, the weapons held and their
//! properties, critical hits, and the melee and ranged attack and damage bonuses.

use crate::stats::{SLOT_CREATURE_WEAPON, SLOT_LEFT, SLOT_RIGHT, ac_feat_mod, base_attack_bonus, dex_mod, feat_ladder, first_feat, has_feat, weapon_focus, weapon_specialization};
use crate::*;

/// Wield types: the off hand keeps a double-bladed right-hand weapon; thrown weapons.
pub const WIELD_DOUBLE: u8 = 3;
pub const WIELD_THROWN: u8 = 7;
/// Lightsabers by base item type.
const LIGHTSABERS: std::ops::RangeInclusive<i32> = 8..=10;
/// Item property types: keen (doubles the threat range), mighty (limits a ranged weapon's
/// STR damage bonus to its value).
pub const PROPERTY_KEEN: u16 = 0x1c;
pub const PROPERTY_MIGHTY: u16 = 0x1e;
/// The form whose lightsaber criticals hit harder.
const FORM_CRITICAL: i32 = 0x106;

/// Project Redemption custom feat: **Cantina Brawler** (`0x10e` / `270`).
///
/// Positioned strictly after retail `feat.2da` (`0..=244`), lightsaber/Force forms
/// (`0x102..=0x10c`), and `FORCE_RESONANCE` (`0x10d`), placing it at the very end of the
/// Level-Up and Character Feats menus. Single mechanical effect: adds positive Strength
/// modifier to unarmed attack damage a second time (`2x STR_mod` total on unarmed strikes).
/// Zero other effects.
pub const FEAT_CANTINA_BRAWLER: u16 = 0x10e;
/// Custom talk-table StrRef for Cantina Brawler's display name (`ResHost::talk_text`).
pub const STRREF_CANTINA_BRAWLER_NAME: u32 = 0x00F0_010E;
/// Custom talk-table StrRef for Cantina Brawler's feat card description (`ResHost::talk_text`).
pub const STRREF_CANTINA_BRAWLER_DESC: u32 = 0x00F0_010F;
/// Custom icon ResRef for Cantina Brawler (`pack/ui/pr_feat_brawler.{tga,png}`).
pub const CANTINA_BRAWLER_ICON: &[u8] = b"pr_feat_brawler";
/// Display name for the Cantina Brawler feat (pure ASCII).
pub const CANTINA_BRAWLER_NAME: &str = "Cantina Brawler";
/// KOTOR II feat card description for Cantina Brawler (pure ASCII).
pub const CANTINA_BRAWLER_DESC: &str = "Prerequisites:\nNone\n\nAdds your Strength modifier to unarmed attack damage a second time (2x STR modifier on unarmed strikes). No other effects.";

/// Project Redemption teachable companion feat: **Tactical Precognition** (`0x10f` / `271`).
///
/// Taught by Mikal (Disciple) on the Ebon Hawk after his analytical combat discipline arc
/// (paralleling Handmaiden's Battle Precognition WIS-to-Defense training). Never freely
/// pickable on level-up; granted via dialogue. Adds positive Intelligence modifier to
/// Melee and Ranged Attack rolls (applies regardless of armor worn).
pub const FEAT_TACTICAL_INSIGHT: u16 = 0x10f;
/// Custom talk-table StrRef for Tactical Precognition's display name (`ResHost::talk_text`).
pub const STRREF_TACTICAL_INSIGHT_NAME: u32 = 0x00F0_0110;
/// Custom talk-table StrRef for Tactical Precognition's feat card description (`ResHost::talk_text`).
pub const STRREF_TACTICAL_INSIGHT_DESC: u32 = 0x00F0_0111;
/// Authentic KOTOR II Precognition icon ResRef for Tactical Precognition (`spells.2da` row 178).
pub const TACTICAL_INSIGHT_ICON: &[u8] = b"ip_precog";
/// Display name for the Tactical Precognition feat (pure ASCII).
pub const TACTICAL_INSIGHT_NAME: &str = "Tactical Precognition";
/// KOTOR II feat card description for Tactical Precognition (pure ASCII).
pub const TACTICAL_INSIGHT_DESC: &str = "Prerequisites:\nTaught by Mikal (Disciple)\n\nMikal's analytical combat discipline lets you read an opponent's stance and recurring tactical patterns before they strike. Adds your positive Intelligence modifier to Melee and Ranged Attack rolls (applies regardless of armor worn).";

/// Extra damage granted by **Cantina Brawler**: adds `+STR_mod` a second time strictly on
/// unarmed attacks when `str_mod > 0`, and `0` in every other case (negative/zero STR,
/// armed melee, ranged, or missing feat).
#[inline]
pub const fn cantina_brawler_extra_str_damage(has_cantina_brawler: bool, is_unarmed: bool, str_mod: i32) -> i32 {
    if has_cantina_brawler && is_unarmed && str_mod > 0 { str_mod } else { 0 }
}

/// Attack bonus granted by Mikal's **Tactical Precognition** (`FEAT_TACTICAL_INSIGHT`, `0x10f`):
/// adds `+INT_mod` to Melee and Ranged Attack rolls when `has_feat && int_mod > 0`, and `0`
/// otherwise (never penalizes low INT). Applies regardless of armor worn.
#[inline]
pub const fn tactical_insight_attack_bonus(has_feat: bool, int_mod: i32) -> i32 {
    if has_feat && int_mod > 0 { int_mod } else { 0 }
}

/// Project Redemption Intelligence -> Critical Hit Rate bonus:
/// grants `+1` critical threat range per `+2` positive Intelligence modifier starting at
/// `INT 12` (`int_mod = +1`), capped at `+4` (`+20%` threat at `INT 24+`):
/// - `INT <= 11` (`int_mod <= 0`): `+0` (preserves 100% vanilla INT=10 parity)
/// - `INT 12..=15` (`int_mod +1..=+2`): `+1` (+5% crit)
/// - `INT 16..=19` (`int_mod +3..=+4`): `+2` (+10% crit)
/// - `INT 20..=23` (`int_mod +5..=+6`): `+3` (+15% crit)
/// - `INT >= 24` (`int_mod >= +7`): `+4` (+20% crit max)
///
/// Applied additively AFTER weapon Keen and Critical Strike multipliers (never multiplied 4x).
#[inline]
pub const fn int_critical_threat_bonus(int_mod: i32) -> i32 {
    if int_mod <= 0 {
        0
    } else {
        let bonus = (int_mod + 1) / 2;
        if bonus > 4 { 4 } else { bonus }
    }
}

/// Resolves Project Redemption's custom StrRefs for **Cantina Brawler** without mutating `dialog.tlk`.
#[inline]
pub const fn cantina_brawler_strref_text(strref: u32) -> Option<&'static str> {
    match strref & 0x00ff_ffff {
        STRREF_CANTINA_BRAWLER_NAME => Some(CANTINA_BRAWLER_NAME),
        STRREF_CANTINA_BRAWLER_DESC => Some(CANTINA_BRAWLER_DESC),
        _ => None,
    }
}

/// Resolves Project Redemption's custom StrRefs for **Tactical Precognition** without mutating `dialog.tlk`.
#[inline]
pub const fn tactical_insight_strref_text(strref: u32) -> Option<&'static str> {
    match strref & 0x00ff_ffff {
        STRREF_TACTICAL_INSIGHT_NAME => Some(TACTICAL_INSIGHT_NAME),
        STRREF_TACTICAL_INSIGHT_DESC => Some(TACTICAL_INSIGHT_DESC),
        _ => None,
    }
}

/// Resolves any Project Redemption custom feat StrRef (`Cantina Brawler`, `Tactical Precognition`)
/// without mutating `dialog.tlk`.
#[inline]
pub const fn custom_feat_strref_text(strref: u32) -> Option<&'static str> {
    if let Some(text) = cantina_brawler_strref_text(strref) {
        Some(text)
    } else {
        tactical_insight_strref_text(strref)
    }
}

/// The creature's current attack (CSWSCombatRound::GetAttack of the round's index); Left
/// without a combat round, where the game reads through null.
pub fn current_attack<W: Creatures + CombatRounds + ?Sized>(w: &W, c: W::Creature) -> Answer<W::Attack> {
    let round = w.combat_round(c).need()?;
    Ok(w.attack(round, w.round_field(round, RoundField::CurrentAttack) as u8))
}

/// The item in one of the creature's slots (None for none); Left without an inventory.
pub fn held<W: Creatures + Items + ?Sized>(w: &W, c: W::Creature, slot: u32) -> Answer<Option<W::Item>> {
    let inventory = w.inventory(c).need()?;
    w.item_in_slot(inventory, slot)
}

/// An item's base item, where the game reads through it: Left for no item or no base item
/// (the game would crash).
pub fn base_of<W: Items + ?Sized>(w: &W, item: Option<W::Item>) -> Answer<W::BaseItem> {
    w.item_base(item.need()?)?.need()
}

fn field<W: Items + ?Sized>(w: &W, base: W::BaseItem, field: BaseItemField) -> u8 {
    w.base_field(base, field) as u8
}

/// CSWSItem::: a lightsaber by its base item type.
pub fn is_lightsaber<W: Items + ?Sized>(w: &W, item: W::Item) -> bool {
    LIGHTSABERS.contains(&w.item_base_type(item))
}

/// CSWSCreature::: a lightsaber in the right hand.
pub fn has_lightsaber<W: Creatures + Items + ?Sized>(w: &W, c: W::Creature) -> Answer<bool> {
    Ok(held(w, c, SLOT_RIGHT)?.is_some_and(|right| is_lightsaber(w, right)))
}

/// CSWSCreature::GetRelativeWeaponSize(item): the weapon's size less the
/// creature's, -10 outside -2..=1.
pub fn relative_weapon_size<W: Creatures + Items + ?Sized>(w: &W, c: W::Creature, item: Option<W::Item>) -> Answer<i32> {
    let base = base_of(w, item)?;
    let size = (field(w, base, BaseItemField::Size) as i32).wrapping_sub(w.size(c));
    Ok(if !(-2..=1).contains(&size) { -10 } else { size })
}

/// CSWSItem:: search: the first property of this type (and subtype, unless 0)
/// in either list whose upgrade slot (if it needs one) is filled.
pub fn find_property<W: Items + ?Sized>(w: &W, item: W::Item, kind: u16, subtype: u16) -> Option<W::Property> {
    let upgrades = w.item_upgrades(item);
    for list in 0..2 {
        let count = w.property_count(item, list);
        for i in 0..count.max(0) as usize {
            let property = w.property(item, list, i);
            let slot = w.property_upgrade_slot(property);
            let active = slot == 0xff || 1u32.wrapping_shl(slot as u32) & upgrades != 0;
            if active && w.property_type(property) == kind && (subtype == 0 || w.property_subtype(property) == subtype) {
                return Some(property);
            }
        }
    }
    None
}

/// CSWSCreatureStats::GetWeaponFinesse(item): the DEX modifier beats STR's, and
/// the item is a lightsaber with feat 0xc1 or a light weapon (wield 1-3) with feat 0xc2.
pub fn weapon_finesse<W: World + ?Sized>(w: &W, s: W::Stats, item: Option<W::Item>) -> Answer<bool> {
    let Some(item) = item else { return Ok(false) };
    let strength = w.ability_modifier(s, Ability::Str);
    if dex_mod(w, s, false)? as i8 <= strength {
        return Ok(false);
    }
    if is_lightsaber(w, item) && has_feat(w, s, 0xc1) {
        return Ok(true);
    }
    let wield = field(w, base_of(w, Some(item))?, BaseItemField::WieldType);
    Ok(matches!(wield, 1..=3) && has_feat(w, s, 0xc2))
}

/// The weapon an attack uses: the right hand's, or for the off hand the left's unless the
/// right one is double-bladed, which stays.
fn attack_weapon<W: World + ?Sized>(w: &W, c: W::Creature, offhand: bool) -> Answer<Option<W::Item>> {
    let mut weapon = held(w, c, SLOT_RIGHT)?;
    if offhand && weapon.is_some() && field(w, base_of(w, weapon)?, BaseItemField::WieldType) != WIELD_DOUBLE {
        weapon = held(w, c, SLOT_LEFT)?;
    }
    Ok(weapon)
}

/// : the lowest d20 roll that threatens a critical hit - 21 less the
/// weapon's threat (doubled by a keen property; 1 unarmed), plus the threat again, twice or
/// three times for some special attacks.
pub fn critical_threat<W: World + ?Sized>(w: &W, s: W::Stats, offhand: bool) -> Answer<i32> {
    let Some(creature) = w.stats_creature(s) else { return Ok(21) };
    let mut weapon = attack_weapon(w, creature, offhand)?;
    let mut threat = 0i32;
    if weapon.is_none() {
        weapon = held(w, creature, SLOT_CREATURE_WEAPON)?;
        if weapon.is_none() {
            threat = 1;
        }
    }
    let mut range = 0i32;
    if let Some(weapon) = weapon {
        threat = field(w, base_of(w, Some(weapon))?, BaseItemField::CriticalThreat) as i32;
        if find_property(w, weapon, PROPERTY_KEEN, 0).is_some() {
            range += threat;
        }
    }
    range += threat;
    range += match w.attack_special(current_attack(w, creature)?) {
        8 | 31 => threat,
        19 | 20 => threat * 2,
        77 | 81 => threat * 3,
        _ => 0,
    };
    if range > 0 {
        let int_mod = w.ability_modifier(s, Ability::Int) as i32;
        range += int_critical_threat_bonus(int_mod);
        Ok((21 - range).max(2))
    } else {
        Ok(21)
    }
}

/// CSWSCreatureStats::GetCriticalHitMultiplier(off hand): the weapon's (2 without
/// one), +1 for some special attacks, +1 in form 0x106 with a lightsaber in the right hand.
pub fn critical_multiplier<W: World + ?Sized>(w: &W, s: W::Stats, offhand: bool) -> Answer<i32> {
    let creature = w.stats_creature(s).need()?;
    let weapon = attack_weapon(w, creature, offhand)?;
    let mut multiplier = 2i32;
    if weapon.is_some() {
        multiplier = field(w, base_of(w, weapon)?, BaseItemField::CriticalMultiplier) as i32;
    }
    if matches!(w.attack_special(current_attack(w, creature)?), 17 | 18 | 28 | 29 | 82 | 83) {
        multiplier += 1;
    }
    if has_lightsaber(w, creature)? && w.active_form(creature) == FORM_CRITICAL {
        multiplier += 1;
    }
    Ok(multiplier)
}

/// x times a double constant, truncated (fild, fmul qword, _ftol).
fn times(x: i32, factor: f64) -> i32 {
    ftol(x as f64 * factor)
}

/// The weapon specialization and damage feats every weapon gets: +6/+4/+2.
pub const DAMAGE_FEATS: [(u16, i32); 3] = [(0x9b, 6), (0x9a, 4), (0x99, 2)];
/// The melee damage feats: either of a pair gives the bonus.
pub const MELEE_DAMAGE_FEATS: [(u16, u16, i32); 3] = [(0x9b, 0xae, 6), (0x9a, 0xad, 4), (0x99, 0xac, 2)];
/// The ranged damage feats.
pub const RANGED_DAMAGE_FEATS: [(u16, i32); 5] = [(0xf4, 8), (0xf3, 6), (0xf2, 4), (0xf1, 2), (0xf0, 1)];

/// The first pair with either feat gives its bonus.
pub fn first_feat_pair<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, feats: &[(u16, u16, i32)]) -> i32 {
    feats.iter().find(|&&(a, b, _)| has_feat(w, s, a) || has_feat(w, s, b)).map_or(0, |&(_, _, bonus)| bonus)
}

/// CSWSCreatureStats::GetMeleeDamageBonus(off hand): 0 with a ranged weapon; the
/// STR modifier (positive halved in the off hand, or 1.5 times with a two-handed weapon:
/// one size up and not double), +2 weapon specialization, +6/+4/+2 by feat.
pub fn melee_damage_bonus<W: World + ?Sized>(w: &W, s: W::Stats, offhand: bool) -> Answer<i32> {
    let creature = w.stats_creature(s).need()?;
    let weapon = if offhand {
        let right = held(w, creature, SLOT_RIGHT)?;
        if right.is_some() && field(w, base_of(w, right)?, BaseItemField::WieldType) == WIELD_DOUBLE { right } else { held(w, creature, SLOT_LEFT)? }
    } else {
        held(w, creature, SLOT_RIGHT)?
    };
    if weapon.is_some() && field(w, base_of(w, weapon)?, BaseItemField::Ranged) > 0 {
        return Ok(0);
    }
    let strength = w.ability_modifier(s, Ability::Str) as i32;
    let mut total = 0i32;
    if offhand {
        total += if strength > 0 { times(strength, 0.5) } else { strength };
    } else {
        let (base, size) = if weapon.is_some() {
            let base = base_of(w, weapon)?;
            (Some(base), (field(w, base, BaseItemField::Size) as i32).wrapping_sub(w.size(creature)))
        } else {
            (None, -10)
        };
        if size == 1 && base.is_some_and(|b| field(w, b, BaseItemField::WieldType) != WIELD_DOUBLE) {
            total += if strength > 0 { times(strength, 1.5) } else { strength };
        } else {
            total += strength;
        }
        let unarmed = weapon.is_none() || base.is_some_and(|b| matches!(field(w, b, BaseItemField::ItemType), 0x13 | 0x14));
        total += cantina_brawler_extra_str_damage(has_feat(w, s, FEAT_CANTINA_BRAWLER), unarmed, strength);
    }
    if weapon_specialization(w, s, weapon)? {
        total += 2;
    }
    total += first_feat_pair(w, s, &MELEE_DAMAGE_FEATS);
    Ok(total)
}

/// CSWSCreatureStats::GetRangedDamageBonus: 0 without a ranged weapon in the right
/// hand (none counts); a thrown weapon's STR modifier, or a negative STR modifier, or with a
/// mighty property the lower of STR and its value; +2 weapon specialization, +6/+4/+2 and
/// +8/+6/+4/+2/+1 by feat.
pub fn ranged_damage_bonus<W: World + ?Sized>(w: &W, s: W::Stats) -> Answer<i32> {
    let creature = w.stats_creature(s).need()?;
    let weapon = held(w, creature, SLOT_RIGHT)?;
    let mut total = 0i32;
    if let Some(item) = weapon {
        let base = base_of(w, weapon)?;
        if field(w, base, BaseItemField::Ranged) == 0 {
            return Ok(0);
        }
        let strength = w.ability_modifier(s, Ability::Str) as i32;
        let mut bonus = 0;
        if field(w, base, BaseItemField::WieldType) == WIELD_THROWN {
            bonus = strength;
        } else {
            if strength < 0 {
                bonus = strength;
            }
            if let Some(mighty) = find_property(w, item, PROPERTY_MIGHTY, 0) {
                bonus = strength.min(w.property_value(mighty) as i32);
            }
        }
        total += bonus;
    }
    if weapon_specialization(w, s, weapon)? {
        total += 2;
    }
    total += first_feat(w, s, &DAMAGE_FEATS);
    total += first_feat(w, s, &RANGED_DAMAGE_FEATS);
    Ok(total)
}

/// The penalty for fighting with two weapons, and the feats that soften it.
fn two_weapon_penalty<W: World + ?Sized>(w: &W, s: W::Stats, c: W::Creature, offhand: bool, other: Option<W::Item>, sized: Option<W::Item>, ranged: bool) -> Answer<i32> {
    if !offhand {
        if other.is_none() || field(w, base_of(w, other)?, BaseItemField::TwoWeapon) == 0 {
            return Ok(0);
        }
        let mut penalty = -6;
        let size = relative_weapon_size(w, c, sized)?;
        // Melee: a weapon of exactly -1 relative size; ranged: any smaller.
        let small = if ranged { size <= -1 } else { size == -1 };
        if small || field(w, base_of(w, sized)?, BaseItemField::WieldType) == WIELD_DOUBLE {
            penalty += 2;
        }
        penalty += first_feat(w, s, &[(0x55, 4), (9, 2)]);
        penalty += first_feat(w, s, &[(0xa1, 2), (0xa0, 2), (0x9f, 1)]);
        Ok(penalty)
    } else {
        if other.is_none() {
            return Ok(0);
        }
        let mut penalty = -10;
        penalty += first_feat(w, s, &[(0x55, 8), (9, 6), (3, 4)]);
        penalty += first_feat(w, s, &[(0xa1, 1)]);
        Ok(penalty)
    }
}

/// The Force powers known that add to lightsaber attacks: +3/+2/+1.
fn lightsaber_feats<W: World + ?Sized>(w: &W, s: W::Stats, weapon: Option<W::Item>) -> i32 {
    if weapon.is_some_and(|item| is_lightsaber(w, item)) { feat_ladder(w, s, [0x9e, 0x9d, 0x9c]) } else { 0 }
}

/// CSWSCreatureStats::GetMeleeAttackBonus(off hand, with base, single weapon, swapped)
/// : 0 with a ranged weapon; with base (exactly 1): the effects' attack bonus and the
/// base attack bonus; DEX (weapon finesse) or STR modifier; weapon focus; lightsaber feats
/// unless single, the two-weapon penalty; the empty-hand feats.
pub fn melee_attack_bonus<W: World + ?Sized>(w: &W, s: W::Stats, offhand: bool, with_base: bool, single: bool, swapped: bool) -> Answer<i32> {
    let creature = w.stats_creature(s).need()?;
    let weapon = held(w, creature, if offhand && !swapped { SLOT_LEFT } else { SLOT_RIGHT })?;
    if weapon.is_some() && field(w, base_of(w, weapon)?, BaseItemField::Ranged) > 0 {
        return Ok(0);
    }
    let mut total = 0i32;
    if with_base {
        let effects = crate::effects::attack_effects(w, creature, None, crate::effects::attack_kind(w, creature, false, offhand)?)?;
        total = (base_attack_bonus(w, s)? as i32).wrapping_add(effects);
        total += tactical_insight_attack_bonus(
            has_feat(w, s, FEAT_TACTICAL_INSIGHT),
            w.ability_modifier(s, Ability::Int) as i32,
        );
    }
    total += if weapon_finesse(w, s, weapon)? { dex_mod(w, s, false)? as i8 as i32 } else { w.ability_modifier(s, Ability::Str) as i32 };
    if weapon_focus(w, s, weapon)? {
        total += 1;
    }
    total += lightsaber_feats(w, s, weapon);
    if !single {
        let other = held(w, creature, if !swapped { SLOT_LEFT } else { SLOT_RIGHT })?;
        total += two_weapon_penalty(w, s, creature, offhand, other, other, false)?;
    }
    total += ac_feat_mod(w, s)? as i32;
    Ok(total)
}

/// +10 down to +1 for the best of these feats.
pub const RANGED_ATTACK_FEATS: [(u16, i32); 10] = [(0x87, 10), (0x86, 9), (0x85, 8), (0x84, 7), (0x83, 6), (0x82, 5), (0x81, 4), (0x80, 3), (0x7f, 2), (0x7e, 1)];

/// CSWSCreatureStats::GetRangedAttackBonus(off hand, with base, -): 0 with a melee
/// weapon in the right hand; with base (exactly 1): the effects' attack bonus and the base
/// attack bonus; the two-weapon penalty; the DEX modifier; weapon focus; +10..+1 by feat; the
/// empty-hand feats.
pub fn ranged_attack_bonus<W: World + ?Sized>(w: &W, s: W::Stats, offhand: bool, with_base: bool) -> Answer<i32> {
    let creature = w.stats_creature(s).need()?;
    let weapon = held(w, creature, SLOT_RIGHT)?;
    if weapon.is_some() && field(w, base_of(w, weapon)?, BaseItemField::Ranged) == 0 {
        return Ok(0);
    }
    let mut total = 0i32;
    if with_base {
        let effects = crate::effects::attack_effects(w, creature, None, crate::effects::attack_kind(w, creature, false, offhand)?)?;
        total = (base_attack_bonus(w, s)? as i32).wrapping_add(effects);
        total += tactical_insight_attack_bonus(
            has_feat(w, s, FEAT_TACTICAL_INSIGHT),
            w.ability_modifier(s, Ability::Int) as i32,
        );
    }
    let left = held(w, creature, SLOT_LEFT)?;
    // Off hand: the penalty applies when the right hand holds a weapon.
    let other = if offhand { weapon } else { left };
    total += two_weapon_penalty(w, s, creature, offhand, other, weapon, true)?;
    total += dex_mod(w, s, false)? as i8 as i32;
    if weapon_focus(w, s, weapon)? {
        total += 1;
    }
    total += first_feat(w, s, &RANGED_ATTACK_FEATS);
    total += ac_feat_mod(w, s)? as i32;
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_halves_truncate() {
        // STR modifiers halved (off hand) and one and a half times (two-handed), truncated.
        assert_eq!(times(3, 0.5), 1);
        assert_eq!(times(3, 1.5), 4);
        assert_eq!(times(1, 0.5), 0);
    }
}
