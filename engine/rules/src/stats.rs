//! CSWSCreatureStats: classes and levels, abilities, the base attack bonus and saves, skills,
//! feats, immunities, Force powers and their cost (rules batch 1, and the engine-function
//! helpers they share with world.rs).

use crate::effects::{Bonus, effect_bonus};
use crate::tables::{self, class_table, multiplier_set, scaled_bonus};
use crate::*;

/// The feat whose save bonus depends on the share of hit points left.
pub const FEAT_SAVES_BY_HIT_POINTS: u16 = 199;
/// The Steam achievement GetSkillRank unlocks: skill 4 at 30, for the PC.
pub const ACHIEVEMENT_SKILL: u8 = 4;
pub const ACHIEVEMENT_RANK: i32 = 30;

// --- feats ---------------------------------------------------------------------------------------

/// CExoArrayList<ushort>::Contains on one of the stats' feat lists.
pub fn list_contains<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, list: FeatList, feat: u16) -> bool {
    let n = w.feat_list_len(s, list);
    (0..n.max(0) as usize).any(|i| w.feat_list_at(s, list, i) == feat)
}

/// A feat list's element: 0xffff past its end.
pub fn feat_at<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, list: FeatList, index: u16) -> u16 {
    if index as i32 >= w.feat_list_len(s, list) {
        return 0xffff;
    }
    w.feat_list_at(s, list, index as usize)
}

/// CSWSCreatureStats::HasFeat(feat): in either feat list.
pub fn has_feat<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, feat: u16) -> bool {
    list_contains(w, s, FeatList::Feats, feat) || list_contains(w, s, FeatList::BonusFeats, feat)
}

/// The uses of a feat left today: 0 if undefined or not had, 100 for one with no
/// use record (unlimited), else uses per day minus used, as a byte, at most 100.
pub fn feat_remaining_uses<W: Tables + CreatureStats + ?Sized>(w: &W, s: W::Stats, feat: u16) -> Answer<u8> {
    let Some(def) = tables::feat(w, feat)? else { return Ok(0) };
    if !has_feat(w, s, feat) {
        return Ok(0);
    }
    let count = w.feat_use_count(s);
    let record = (0..count.max(0) as usize).find(|&i| w.feat_use_feat(s, i) == feat);
    Ok(match record {
        None => 100,
        Some(i) => w.feat_uses_per_day(def).wrapping_sub(w.feat_use_used(s, i)).min(100),
    })
}

/// +3, +2 or +1 for the best of three feats (in this order).
pub fn feat_ladder<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, feats: [u16; 3]) -> i32 {
    feats.iter().zip([3, 2, 1]).find(|(feat, _)| has_feat(w, s, **feat)).map_or(0, |(_, bonus)| bonus)
}

/// The first of these feats had gives its bonus.
pub fn first_feat<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, feats: &[(u16, i32)]) -> i32 {
    feats.iter().find(|(feat, _)| has_feat(w, s, *feat)).map_or(0, |&(_, bonus)| bonus)
}

// --- classes and levels --------------------------------------------------------------------------

/// A class slot's level, less its drained levels when asked, not below 0; 0 past
/// the creature's classes.
pub fn class_level<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, slot: u8, drained: bool) -> u8 {
    if slot >= w.class_count(s) {
        return 0;
    }
    let level = w.slot_level(s, slot) as i32;
    let lost = if drained { w.slot_drained(s, slot) as i32 } else { 0 };
    (level - lost).max(0) as u8
}

/// A class slot's drained levels, 0 past the creature's classes.
pub fn class_drained_levels<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, slot: u8) -> u8 {
    if slot >= w.class_count(s) {
        return 0;
    }
    w.slot_drained(s, slot)
}

/// The creature's class slots, with each slot's class.
pub fn class_slots<W: CreatureStats + ?Sized>(w: &W, s: W::Stats) -> impl Iterator<Item = (u8, u8)> + '_ {
    let count = w.class_count(s);
    (0..count).map(move |i| (i, w.slot_class(s, i)))
}

/// The class in a slot as some functions read it: 0xff past the creature's classes.
pub fn slot_class_or_none<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, slot: u8) -> u8 {
    if slot < w.class_count(s) { w.slot_class(s, slot) } else { 0xff }
}

/// The player's record of a level-up: the record at `index`; None past the end, for
/// anyone but a PC, or for a null record.
pub fn level_stats<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, index: u8) -> Option<W::LevelRecord> {
    if w.is_pc(s) == 0 || index as i32 >= w.level_record_count(s) {
        return None;
    }
    w.level_record(s, index as usize)
}

/// CSWSCreatureStats::GetLevel(drained): the class levels (read from the owning
/// creature's stats) summed as a byte; for a scaled creature that isn't a PC, its levels less
/// one plus the player's level at its spawn (or G_PC_LEVEL) times LevelMult, not below 0
/// (else 1).
pub fn level<W: World + ?Sized>(w: &W, s: W::Stats, drained: bool) -> Answer<u8> {
    level_with(w, s, drained, None)
}

/// GetLevel(drained) as it would answer once `slot`'s drained levels were `value` (negative
/// level's apply asks it after writes them).
pub fn level_with<W: World + ?Sized>(w: &W, s: W::Stats, drained: bool, slot_drained: Option<(u8, u8)>) -> Answer<u8> {
    let count = w.class_count(s);
    let creature = w.stats_creature(s);
    let mut sum = 0i32;
    if count > 0 {
        let inner = creature.and_then(|c| w.creature_stats(c)).need()?;
        sum = (0..count)
            .map(|i| match slot_drained {
                Some((slot, value)) if slot == i && drained => (w.slot_level(inner, i) as i32 - value as i32).max(0),
                _ => class_level(w, inner, i, drained) as i32,
            })
            .sum();
    }
    let Some(creature) = creature else { return Ok(sum as u8) };
    let owner = w.creature_stats(creature).need()?;
    if w.is_pc(owner) != 0 {
        return Ok(sum as u8);
    }
    let Some(set) = multiplier_set(w, creature) else { return Ok(sum as u8) };
    let multiplier = w.autobalance(set, b"LevelMult")?;
    let mut at_spawn = w.level_at_spawn(creature) as i8;
    if at_spawn == 0 {
        at_spawn = w.pc_level()? as i8;
    }
    let at_spawn = (at_spawn as i32).max(1);
    let level = sum - 1 + ftol(at_spawn as f64 * multiplier as f64);
    Ok(if level < 0 { 1 } else { level as u8 })
}

/// The experience the next level takes: the table's entry for GetLevel(0).
pub fn experience_needed<W: World + ?Sized>(w: &W, s: W::Stats) -> Answer<u32> {
    let level = level(w, s, false)?;
    w.experience_for_level(level)
}

// --- attack and saves ----------------------------------------------------------------------------

/// CSWSCreatureStats::GetBaseAttackBonus: each class's bonus at its level, plus
/// ToHitMult times the spawn level for a scaled creature; or the fixed bonus if it has one.
pub fn base_attack_bonus<W: World + ?Sized>(w: &W, s: W::Stats) -> Answer<u32> {
    let mut sum = 0i32;
    w.rules()?;
    for (slot, class) in class_slots(w, s) {
        let level = class_level(w, s, slot, false);
        if let Some(def) = w.class(class)? {
            sum = sum.wrapping_add(class_table(w, def, ClassTable::Attack, level) as i32);
        }
    }
    let creature = w.stats_creature(s).need()?;
    if let Some(set) = multiplier_set(w, creature) {
        sum = sum.wrapping_add(scaled_bonus(w, creature, set, b"ToHitMult")?);
    }
    let fixed = w.fixed_attack_bonus(s);
    Ok(if fixed != 0 { fixed as u32 } else { sum as u32 })
}

/// The feats that add to every base save: +3, +2 or +1 (the best one had).
const SAVE_FEATS: [(u16, i8); 3] = [(0x16, 3), (0x15, 2), (0xd, 1)];

/// A base save: the classes' table
/// entries at their levels summed as a signed byte, plus SaveMult times the spawn level for a
/// scaled creature, plus the save feats.
pub fn base_save<W: World + ?Sized>(w: &W, s: W::Stats, table: ClassTable) -> Answer<u8> {
    let mut save = 0i8;
    w.rules()?;
    for (slot, class) in class_slots(w, s) {
        if let Some(def) = w.class(class)? {
            let level = class_level(w, s, slot, false);
            save = save.wrapping_add(class_table(w, def, table, level) as i8);
        }
    }
    let creature = w.stats_creature(s).need()?;
    if let Some(set) = multiplier_set(w, creature) {
        save = save.wrapping_add(scaled_bonus(w, creature, set, b"SaveMult")? as i8);
    }
    if let Some(&(_, bonus)) = SAVE_FEATS.iter().find(|(feat, _)| has_feat(w, s, *feat)) {
        save = save.wrapping_add(bonus);
    }
    Ok(save as u8)
}

/// The effects' bonus to a save, unless only the base save is asked for (versus anything).
fn save_effects<W: World + ?Sized>(w: &W, s: W::Stats, base_only: bool, kind: Save) -> Answer<i32> {
    if base_only {
        return Ok(0);
    }
    let creature = w.stats_creature(s).need()?;
    effect_bonus(w, creature, None, Bonus::Save { kind: kind as u8, versus: 0 })
}

/// GetFortSavingThrow(base only): CON modifier + base save + effects + the stats'
/// own fortitude bonus.
pub fn fort_save<W: World + ?Sized>(w: &W, s: W::Stats, base_only: bool) -> Answer<i32> {
    let effects = save_effects(w, s, base_only, Save::Fort)?;
    let base = base_save(w, s, ClassTable::Fort)? as i8 as i32;
    Ok(w.ability_modifier(s, Ability::Con) as i32 + base + effects + w.save_bonus(s, Save::Fort) as i32)
}

/// GetWillSavingThrow(base only): WIS modifier + base save + effects + bonus.
pub fn will_save<W: World + ?Sized>(w: &W, s: W::Stats, base_only: bool) -> Answer<i32> {
    let effects = save_effects(w, s, base_only, Save::Will)?;
    let base = base_save(w, s, ClassTable::Will)? as i8 as i32;
    Ok(w.ability_modifier(s, Ability::Wis) as i32 + base + effects + w.save_bonus(s, Save::Will) as i32)
}

/// GetReflexSavingThrow(base only): bonus + GetDEXMod(0) + base save + effects.
pub fn reflex_save<W: World + ?Sized>(w: &W, s: W::Stats, base_only: bool) -> Answer<i32> {
    let effects = save_effects(w, s, base_only, Save::Reflex)?;
    let dex = dex_mod(w, s, false)? as i8 as i32;
    let base = base_save(w, s, ClassTable::Reflex)? as i8 as i32;
    Ok(w.save_bonus(s, Save::Reflex) as i32 + dex + base + effects)
}

/// The base save for a kind (1 fortitude, 2 reflex, 3 will).
pub fn base_save_of<W: World + ?Sized>(w: &W, s: W::Stats, save: Save) -> Answer<u8> {
    base_save(
        w,
        s,
        match save {
            Save::Fort => ClassTable::Fort,
            Save::Reflex => ClassTable::Reflex,
            Save::Will => ClassTable::Will,
        },
    )
}

// --- abilities -----------------------------------------------------------------------------------

/// Canonical Project Redemption Undivided (Purple) Balance Zone bounds on KOTOR II's `0..=100`
/// alignment scale (`good_evil`).
pub const BALANCE_ZONE_MIN: u16 = 30;
pub const BALANCE_ZONE_MAX: u16 = 70;
/// Comfortable 31-point band around center `50` required for Undivided Mastery (`+3 CHA`).
pub const BALANCE_MASTERY_MIN: u16 = 35;
pub const BALANCE_MASTERY_MAX: u16 = 65;
/// Minimum combined `G_PC_Light_Total + G_PC_Dark_Total` to awaken Baseline Equilibrium early
/// inside `30..=70` even before earning an explicit `PR_UNDIVIDED_PTS` choice.
pub const BALANCE_BASELINE_MIN_ALIGN_TOTAL: u16 = 6;

/// Canonical Undivided (Purple) Balance buff tier for the Exile PC:
/// - `None`: `0` (outside the Balance Zone `30..=70`, or not yet awakened)
/// - `Baseline`: `+1 CHA` (`30..=70`, active via `undivided_tier >= 1` or `>= 6` total LS/DS pts)
/// - `Mastery`: `+3 CHA` total (replaces `+1`, never stacks to `+4`; `35..=65` with `undivided_tier >= 2`,
///   matching vanilla Base Jedi Light/Dark Side Mastery `+3` 1:1)
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BalanceBuffTier {
    None,
    Baseline,
    Mastery,
}

impl BalanceBuffTier {
    /// Exact Charisma score bonus granted by this Balance tier (`0`, `1`, or `3`).
    /// Grants ONLY Charisma -- zero Saves, zero Defense, zero WIS/INT, zero Max FP,
    /// and zero custom Force-cost overrides.
    #[inline]
    pub const fn charisma_bonus(self) -> u8 {
        match self {
            BalanceBuffTier::None => 0,
            BalanceBuffTier::Baseline => 1,
            BalanceBuffTier::Mastery => 3,
        }
    }
}

/// Evaluates the Exile's active [`BalanceBuffTier`] from `good_evil` (`0..=100`),
/// `undivided_tier` (`0..=2`), and `G_PC_Light_Total` / `G_PC_Dark_Total`.
#[inline]
pub const fn balance_buff_tier_for(
    good_evil: u16,
    undivided_tier: u8,
    light_total: u8,
    dark_total: u8,
) -> BalanceBuffTier {
    if undivided_tier >= 2
        && good_evil >= BALANCE_MASTERY_MIN
        && good_evil <= BALANCE_MASTERY_MAX
    {
        return BalanceBuffTier::Mastery;
    }
    if good_evil >= BALANCE_ZONE_MIN
        && good_evil <= BALANCE_ZONE_MAX
        && (undivided_tier >= 1
            || (light_total as u16) + (dark_total as u16) >= BALANCE_BASELINE_MIN_ALIGN_TOTAL)
    {
        return BalanceBuffTier::Baseline;
    }
    BalanceBuffTier::None
}

pub fn ability_bonus<W: World + ?Sized>(w: &W, s: W::Stats, ability: Ability) -> Answer<u8> {
    let creature = w.stats_creature(s).need()?;
    Ok(effect_bonus(w, creature, None, Bonus::Ability(ability.index()))? as u8)
}

/// An ability score from base + effects + race alone (excluding dynamic Undivided Balance CHA),
/// at least 3. Used when updating the creature's cached effect/base ability modifier so dynamic
/// alignment state never leaves stale cached modifiers after leaving the Balance Zone.
pub fn ability_score_base_and_effects<W: World + ?Sized>(w: &W, s: W::Stats, ability: Ability) -> Answer<u8> {
    let adjustment = w.race_adjustment(w.race(s), ability)? as i32;
    let base = w.ability_base(s, ability) as i32;
    let effects = ability_bonus(w, s, ability)? as i8 as i32;
    let score = base + effects + adjustment;
    Ok(if score <= 3 { 3 } else { score as u8 })
}

/// An ability score: base + effects + race (+ active Undivided Balance CHA & Prestige Mastery
/// bonuses), at least 3.
pub fn ability_score<W: World + ?Sized>(w: &W, s: W::Stats, ability: Ability) -> Answer<u8> {
    let adjustment = w.race_adjustment(w.race(s), ability)? as i32;
    let base = w.ability_base(s, ability) as i32;
    let effects = ability_bonus(w, s, ability)? as i8 as i32;
    let balance = if ability == Ability::Cha { w.balance_charisma_bonus(s) } else { 0 };
    let prestige = w.undivided_prestige_ability_bonus(s, ability);
    let score = base + effects + adjustment + balance + prestige;
    Ok(if score <= 3 { 3 } else { score as u8 })
}

/// CSWSCreature::IsDebilitated(flagged too): held (anything but 0, 1 and 0x10), a
/// party member at 0 hit points or below, or - when asked - flagged.
pub fn debilitated<W: Creatures + ?Sized>(w: &W, c: W::Creature, flagged_too: bool) -> Answer<bool> {
    Ok(!matches!(w.held_state(c), 0 | 1 | 0x10)
        || (w.party_member(c) != 0 && w.current_hit_points(c)? <= 0)
        || (flagged_too && w.state_flag(c) == 1))
}

/// Inventory slot bits: armor, the creature's own weapon (claws), right and left hand.
pub const SLOT_ARMOR: u32 = 2;
pub const SLOT_CREATURE_WEAPON: u32 = 8;
pub const SLOT_RIGHT: u32 = 0x10;
pub const SLOT_LEFT: u32 = 0x20;

/// CSWSCreatureStats::GetDEXMod(armor): the DEX modifier; with armor capped by worn
/// armor (its base item's maximum plus the item's own bonus, when the armor has an armor
/// class); and while debilitated, at most that cap (0 without armor).
pub fn dex_mod<W: World + ?Sized>(w: &W, s: W::Stats, with_armor: bool) -> Answer<u8> {
    let creature = w.stats_creature(s).need()?;
    let dex = w.ability_modifier(s, Ability::Dex) as i32;
    let (mut cap, mut worn, mut has_ac) = (0i32, false, false);
    if with_armor && !debilitated(w, creature, true)? {
        let inventory = w.inventory(creature).need()?;
        if let Some(item) = w.item_in_slot(inventory, SLOT_ARMOR)? {
            worn = true;
            let base = w.item_base(item)?.need()?;
            let armor_class = if w.base_field(base, BaseItemField::IsArmor) as u8 == 1 { w.base_field(base, BaseItemField::ArmorClass) as u8 } else { 0 };
            if armor_class > 0 {
                cap = (w.base_field(base, BaseItemField::MaxDex) as u8 as i32).wrapping_add(w.item_dex_bonus(item));
                has_ac = true;
            }
        }
    }
    let capped = cap >= 0 && worn && has_ac;
    let value = if !capped && !debilitated(w, creature, true)? { dex } else { dex.min(cap) };
    Ok(value as u8)
}

// --- skills --------------------------------------------------------------------------------------

/// A class slot's known talents of a kind (0 Force powers) include `spell` (on
/// each class slot).
pub fn spell_known<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, kind: u8, spell: i32) -> bool {
    let classes = w.class_count(s);
    (0..classes).any(|slot| {
        let count = w.known_count(s, slot, kind);
        (0..count).any(|j| w.known(s, slot, kind, j) == spell)
    })
}

/// Armor the creature isn't proficient in, or heavy armor: -4 to STR and DEX
/// skills.
pub fn armor_penalty<W: Creatures + ?Sized>(w: &W, c: W::Creature) -> bool {
    armor_penalty_flags(w.sight_and_armor_flags(c))
}

/// on the creature's byte: bit 0x10, or bit 8 without bit 2.
pub fn armor_penalty_flags(flags: u8) -> bool {
    flags & 0x10 != 0 || (flags & 8 != 0 && flags & 2 == 0)
}

/// Force powers that add to skill 2 (+8 or +4) and the one that lets it be used untrained.
const SKILL_2_UNTRAINED_POWER: i32 = 0x9c;
const SKILL_2_POWERS: [(i32, i32); 2] = [(0x9e, 8), (0x9d, 4)];

/// A skill rank as a signed byte: at most 127, at least -127.
pub fn clamp_rank(rank: i32) -> u8 {
    rank.clamp(-127, 127) as i8 as u8
}

/// CSWSCreatureStats::GetSkillRank(skill, versus, base only): the ranks; unless
/// only those are asked for, plus the effects (versus an object: a creature's race and
/// alignment count), the key ability's modifier (-4 for STR and DEX skills in armor the
/// creature can't wear well), the armor check penalty, skill feats, Force powers (skill 2)
/// and the computer's bonus in a conversation with one (skill 0). Clamped to -127..=127. An
/// untrained skill that can't be used untrained is 0. Left where the game would unlock its
/// achievement.
pub fn skill_rank<W: World + ?Sized>(w: &W, s: W::Stats, skill: u8, versus: Option<W::Object>, base_only: bool) -> Answer<u8> {
    if skill >= w.skill_count()? {
        return Ok(0);
    }
    if !w.has_skill_ranks(s) {
        return Err(Left);
    }
    let mut rank = w.skill_rank(s, skill) as i32;
    if base_only {
        return Ok(clamp_rank(rank));
    }
    if skill == 2 && rank == 0 && spell_known(w, s, 0, SKILL_2_UNTRAINED_POWER) {
        rank = 1;
    }
    let flags = w.skill_flags(skill as u16)?.need()?;
    if flags >> 1 & 1 == 0 && rank == 0 {
        return Ok(0);
    }
    let creature = w.stats_creature(s).need()?;
    rank = rank.wrapping_add(effect_bonus(w, creature, versus, Bonus::Skill(skill))?);
    match w.skill_key_ability(skill as u16)?.need()? {
        0 => {
            rank += w.ability_modifier(s, Ability::Str) as i32;
            if armor_penalty(w, creature) {
                rank -= 4;
            }
        }
        1 => {
            rank += dex_mod(w, s, false)? as i8 as i32;
            if armor_penalty(w, creature) {
                rank -= 4;
            }
        }
        2 => rank += w.ability_modifier(s, Ability::Con) as i32,
        3 => rank += w.ability_modifier(s, Ability::Int) as i32,
        4 => rank += w.ability_modifier(s, Ability::Wis) as i32,
        5 => rank += w.ability_modifier(s, Ability::Cha) as i32,
        _ => {}
    }
    if flags >> 2 & 1 != 0 {
        let penalty = (w.armor_check_penalty(s, 0) as i32 + w.armor_check_penalty(s, 1) as i32) as i8;
        rank += penalty as i32;
    }
    let placeable = w.placeable_by_id(w.conversation(creature))?;
    rank += match skill {
        0 | 5 | 6 => feat_ladder(w, s, [0x78, 0x77, 0xc]),
        1 | 2 => feat_ladder(w, s, [0x76, 0x75, 7]),
        3 | 4 | 7 => feat_ladder(w, s, [0x7a, 0x79, 10]),
        _ => 0,
    };
    if skill == 0
        && let Some(placeable) = placeable
    {
        rank = rank.wrapping_add(w.placeable_skill_bonus(placeable));
    }
    if skill == 2
        && let Some(&(_, bonus)) = SKILL_2_POWERS.iter().find(|(power, _)| spell_known(w, s, 0, *power))
    {
        rank += bonus;
    }
    // The game unlocks a Steam achievement here, once: leave that call to it.
    if skill == ACHIEVEMENT_SKILL && w.is_pc(s) != 0 && !w.skill_achievement_unlocked() && rank >= ACHIEVEMENT_RANK {
        return Err(Left);
    }
    Ok(clamp_rank(rank))
}

// --- defense and weapons ---------------------------------------------------------------------------

/// CSWSCreatureStats::GetTotalACFeatMod: +3, +2 or +1 by feat, when the hands hold
/// nothing, or only a right-hand weapon of wield type 2 or 4.
pub fn ac_feat_mod<W: World + ?Sized>(w: &W, s: W::Stats) -> Answer<u8> {
    let inventory = w.stats_creature(s).and_then(|c| w.inventory(c)).need()?;
    let (right, left) = (w.item_in_slot(inventory, SLOT_RIGHT)?, w.item_in_slot(inventory, SLOT_LEFT)?);
    let applies = match (right, left) {
        (Some(right), None) => w.item_base(right)?.is_some_and(|base| matches!(w.base_field(base, BaseItemField::WieldType) as u8, 2 | 4)),
        (right, left) => right.is_none() && left.is_none(),
    };
    Ok(if applies { feat_ladder(w, s, [0x73, 0x72, 0x71]) as u8 } else { 0 })
}

/// Whether the creature has the weapon feat its item's base item names ( focus
/// specialization); false for no item or no feat.
pub fn weapon_feat<W: World + ?Sized>(w: &W, s: W::Stats, item: Option<W::Item>, field: BaseItemField) -> Answer<bool> {
    let Some(item) = item else { return Ok(false) };
    let Some(base) = w.item_base(item)? else { return Ok(false) };
    let feat = w.base_field(base, field) as u16;
    Ok(feat != 0 && has_feat(w, s, feat))
}

pub fn weapon_focus<W: World + ?Sized>(w: &W, s: W::Stats, item: Option<W::Item>) -> Answer<bool> {
    weapon_feat(w, s, item, BaseItemField::FocusFeat)
}

pub fn weapon_specialization<W: World + ?Sized>(w: &W, s: W::Stats, item: Option<W::Item>) -> Answer<bool> {
    weapon_feat(w, s, item, BaseItemField::SpecializationFeat)
}

/// : the signed byte less the one, as a byte, not below 0.
pub fn combat_info_difference<W: CreatureStats + ?Sized>(w: &W, s: W::Stats) -> u8 {
    let difference = (w.combat_info_byte(s, 3) as i8 as i32 - w.combat_info_byte(s, 4) as i8 as i32) as i8;
    difference.max(0) as u8
}

pub fn combat_info_sum<W: CreatureStats + ?Sized>(w: &W, s: W::Stats) -> u8 {
    let sum: u32 = (0..3).map(|i| w.combat_info_byte(s, i) as u32).sum();
    sum.min(100) as u8
}

// --- immunities ------------------------------------------------------------------------------------

/// The immunity effect type, and the immunity an effect of it names for "every one".
const EFFECT_IMMUNITY: u16 = 22;
const IMMUNITY_ALL: i32 = 0;

/// : an immunity effect among the
/// creature's effects (sorted: from the index the stats keep, stopping past the type) to this
/// immunity or all, for any race or the attacker's, and no alignment or the attacker's group.
/// Without an attacker only "any race" counts, and an alignment of 0 or -1.
pub fn effect_immunity<W: World + ?Sized>(w: &W, s: W::Stats, immunity: u8, versus: Option<W::Creature>) -> Answer<bool> {
    let immunity = immunity as i32;
    let any_race = w.race_count()? as i32;
    let (race, group) = match versus {
        Some(v) => {
            let theirs = w.creature_stats(v).need()?;
            (w.race(theirs) as i32, alignment_group(w.alignment(theirs)))
        }
        None => (any_race, -1),
    };
    let creature = w.stats_creature(s).need()?;
    let mut i = w.first_effect(s, EffectGroup::Immunity) as i32;
    while i < w.effect_count(creature) {
        let effect = w.effect(creature, i as usize);
        let kind = w.effect_type(effect);
        if kind > EFFECT_IMMUNITY {
            break;
        }
        if kind == EFFECT_IMMUNITY {
            let (which, against, alignment) = (w.effect_int(effect, 0), w.effect_int(effect, 1), w.effect_int(effect, 2));
            if (which == IMMUNITY_ALL || which == immunity) && (against == any_race || against == race) && (alignment == 0 || alignment == group) {
                return Ok(true);
            }
        }
        i += 1;
    }
    Ok(false)
}

// --- Force powers ------------------------------------------------------------------------------------

/// A spell's side, as its holds it.
const SIDE_LIGHT: i8 = 0x47;
const SIDE_DARK: i8 = 0x45;
/// The forms that cost 20% more.
const COSTLY_FORMS: [i32; 2] = [0x10a, 0x10c];
/// Force Body: part of a power's cost is paid in hit points.
const EFFECT_FORCE_BODY: u16 = 110;

/// CSWSpell::GetForcePointCost(alignment, party member, alignment zone, form, CHA modifier)
/// : the ForceAdjust multiplier for party members casting against their side (less
/// 5% per Charisma point, not below 1), the area's alignment zone, at least 1, and 20% more in
/// two forms.
pub fn force_point_cost<W: Tables + ?Sized>(w: &W, spell: W::Spell, alignment: i32, party: bool, zone: i32, form: i32, charisma: i8) -> Answer<i32> {
    let base = w.spell_force_cost(spell) as i32;
    if base == 0 {
        return Ok(0);
    }
    let row = (alignment as u32 / 10) as i32;
    let mut cost = base;
    if party {
        let mut multiplier = 1.0f32;
        let side = match w.spell_side(spell) {
            SIDE_LIGHT => Some(true),
            SIDE_DARK => Some(false),
            _ => None,
        };
        if let Some(light) = side {
            multiplier = w.force_adjust(row, light)?;
        }
        if multiplier > 1.0 && charisma > 0 {
            multiplier = (multiplier as f64 - charisma as f64 * 0.050_000_000_745_058_06) as f32;
            if multiplier < 1.0 {
                multiplier = 1.0;
            }
        }
        cost = (base as f64 * multiplier as f64) as i32;
    }
    let shift = zone / 20;
    if row > 5 {
        cost -= shift;
    } else if row < 5 {
        cost += shift;
    }
    cost = cost.max(1);
    if COSTLY_FORMS.contains(&form) {
        cost = (cost as f64 * 1.200_000_047_683_715_8) as i32;
    }
    Ok(cost)
}

/// What paying for a spell takes: its cost, Force Body's level if the creature is under it,
/// the creature's Force points (as a short) and the creature.
struct Payment<C> {
    cost: i32,
    force_body: Option<i32>,
    points: i32,
    creature: C,
}

/// The zone is Force rating at the creature (`alignment_zone`: Left by default
/// in an area with the table, where costs change by position).
fn payment<W: World + ?Sized>(w: &W, s: W::Stats, spell: W::Spell) -> Answer<Payment<W::Creature>> {
    let creature = w.stats_creature(s).need()?;
    let zone = w.alignment_zone(creature)?;
    let count = w.effect_count(creature);
    let force_body = (0..count.max(0) as usize)
        .map(|i| w.effect(creature, i))
        .find(|&e| w.effect_type(e) == EFFECT_FORCE_BODY)
        .map(|e| w.effect_int(e, 0))
        .filter(|&level| level != -1);
    let creature_stats = w.creature_stats(creature).need()?;
    let cost = force_point_cost(
        w,
        spell,
        w.alignment(s) as i32,
        w.party_member(creature) != 0,
        zone,
        w.active_form(creature),
        w.ability_modifier(creature_stats, Ability::Cha),
    )?;
    let points = (w.force_points(s) as i32 + w.force_points_bonus(s) as i32) as i16 as i32;
    Ok(Payment { cost, force_body, points, creature })
}

/// The Force and hit point costs Force Body takes of a power's base cost:
/// Rank 0 = 50% FP + 50% HP, Rank 1 = 40% FP + 40% HP, Rank 2 = 30% FP + 30% HP;
/// any unrecognized level leaves the full cost in Force points.
pub fn force_body_cost(cost: i32, level: i32) -> (i32, i32) {
    let percent = match level {
        0 => 50,
        1 => 40,
        2 => 30,
        _ => return (cost, 0),
    };
    let share = cost.wrapping_mul(percent) / 100;
    (share, share)
}

/// CSWSCreatureStats::HasSpell(kind, spell, payable): known; when `payable`, also
/// affordable - in Force points, or under Force Body partly in hit points (leaving at least 1).
/// Payable talents of other kinds than Force powers are left to the game.
pub fn has_spell<W: World + ?Sized>(w: &W, s: W::Stats, kind: u8, spell: i32, payable: bool) -> Answer<bool> {
    let known = spell_known(w, s, kind, spell);
    if !payable || !known {
        return Ok(known);
    }
    if kind != 0 {
        return Err(Left);
    }
    let p = payment(w, s, w.spell(spell).need()?)?;
    Ok(match p.force_body {
        Some(level) => {
            let (fp_cost, hp_cost) = force_body_cost(p.cost, level);
            fp_cost <= p.points && w.current_hit_points(p.creature)? as i32 - hp_cost >= 1
        }
        None => p.cost <= p.points,
    })
}

/// CSWSCreatureStats::: the class slot exists and the
/// spell is payable - compared signed so negative Force points never wrap to u32::MAX,
/// and under Force Body matching `has_spell` / `cast_cost` while leaving at least 1 hit point.
pub fn can_cast_as_class<W: World + ?Sized>(w: &W, s: W::Stats, spell: i32, slot: u8) -> Answer<bool> {
    if slot >= w.class_count(s) {
        return Ok(false);
    }
    let Some(spell) = w.spell(spell) else { return Ok(false) };
    let p = payment(w, s, spell)?;
    Ok(match p.force_body {
        Some(level) => {
            let (fp_cost, hp_cost) = force_body_cost(p.cost, level);
            fp_cost <= p.points && w.current_hit_points(p.creature)? as i32 - hp_cost >= 1
        }
        None => p.cost <= p.points,
    })
}

/// CSWSCreatureStats::GetIsInSpellLikeAbilityList(spell): listed and ready. Left
/// without a list (the game reads through it unchecked).
pub fn spell_like_ready<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, spell: i32) -> Answer<bool> {
    let count = w.spell_like_count(s).need()?;
    Ok((0..count.max(0) as usize).any(|i| {
        let e = w.spell_like(s, i);
        e.spell == spell && e.ready == 1
    }))
}

/// : the uses byte of the spell's first spell-like ability entry, 0xff for
/// none.
pub fn spell_like_uses<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, spell: u32) -> Answer<u8> {
    let count = w.spell_like_count(s).need()?;
    Ok((0..count.max(0) as usize).map(|i| w.spell_like(s, i)).find(|e| e.spell as u32 == spell).map_or(0xff, |e| e.uses))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skill_ranks_clamp_to_a_signed_byte_but_not_minus_128() {
        assert_eq!(clamp_rank(5), 5);
        assert_eq!(clamp_rank(127), 0x7f);
        assert_eq!(clamp_rank(300), 0x7f);
        assert_eq!(clamp_rank(-126), 0x82);
        assert_eq!(clamp_rank(-127), 0x81);
        assert_eq!(clamp_rank(-128), 0x81);
        assert_eq!(clamp_rank(i32::MIN), 0x81);
    }

    /// : `and 0x10; jne` (1), `and 8; je` (0), `and 2; jne` (0), else 1.
    #[test]
    fn the_armor_penalty_flags() {
        let on: Vec<u8> = (0..=0x1f).filter(|&f| armor_penalty_flags(f)).collect();
        assert_eq!(on, [8, 9, 0xc, 0xd, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f]);
    }

    #[test]
    fn force_body_cost_splits_fp_and_hp_consistently() {
        assert_eq!(force_body_cost(20, 0), (10, 10));
        assert_eq!(force_body_cost(20, 1), (8, 8));
        assert_eq!(force_body_cost(20, 2), (6, 6));
        assert_eq!(force_body_cost(20, 99), (20, 0));
    }

    #[test]
    fn balance_buff_tier_grants_exact_cha_only_thresholds() {
        // Fresh character with < 6 total alignment points and undivided_tier == 0: no buff.
        assert_eq!(balance_buff_tier_for(50, 0, 0, 0), BalanceBuffTier::None);
        assert_eq!(balance_buff_tier_for(50, 0, 3, 2), BalanceBuffTier::None);
        assert_eq!(BalanceBuffTier::None.charisma_bonus(), 0);

        // Baseline Equilibrium (+1 CHA): 30..=70 via >= 6 total LS/DS points OR undivided_tier >= 1.
        for ge in [30u16, 35, 50, 65, 70] {
            let early = balance_buff_tier_for(ge, 0, 4, 2);
            assert_eq!(early, BalanceBuffTier::Baseline, "ge={ge} with 6 total pts -> Baseline");
            assert_eq!(early.charisma_bonus(), 1);
            let tier1 = balance_buff_tier_for(ge, 1, 0, 0);
            assert_eq!(tier1, BalanceBuffTier::Baseline, "ge={ge} with undivided_tier=1 -> Baseline");
            assert_eq!(tier1.charisma_bonus(), 1);
        }

        // Undivided Mastery (+3 CHA total, replaces +1, never stacks to +4): 35..=65 with undivided_tier >= 2.
        for ge in [35u16, 45, 50, 55, 65] {
            let mastery = balance_buff_tier_for(ge, 2, 30, 30);
            assert_eq!(mastery, BalanceBuffTier::Mastery, "ge={ge} with undivided_tier=2 -> Mastery");
            assert_eq!(mastery.charisma_bonus(), 3);
        }

        // Between 30..=34 and 66..=70 with undivided_tier == 2: gracefully falls back to Baseline (+1 CHA).
        for ge in [30u16, 34, 66, 70] {
            let tier = balance_buff_tier_for(ge, 2, 30, 30);
            assert_eq!(tier, BalanceBuffTier::Baseline, "ge={ge} outside 35..=65 falls back to Baseline");
            assert_eq!(tier.charisma_bonus(), 1);
        }

        // Outside 30..=70 (pure Light > 70 or pure Dark < 30): strictly None (0 CHA), even at tier 2.
        for ge in [0u16, 15, 29, 71, 85, 100] {
            assert_eq!(balance_buff_tier_for(ge, 2, 50, 50), BalanceBuffTier::None, "ge={ge} must yield None");
        }
    }
}
