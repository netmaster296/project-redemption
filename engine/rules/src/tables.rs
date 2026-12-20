//! CSWRules' lookups and CSWClass's tables, and the template scaling (autobalance.2da) the
//! level, attack, saves, armor class and unarmed damage of scaled creatures go through.

use crate::*;

/// The levels CSWClass's per-level tables cover.
pub const CLASS_MAX_LEVEL: u8 = 60;
/// A skill's flag: every class may use it.
pub const SKILL_ALL_CLASSES: u32 = 1 << 3;

/// CSWRules::GetFeat(id): the feat if the id is below the count and the feat is
/// defined.
pub fn feat<W: Tables + ?Sized>(w: &W, id: u16) -> Answer<Option<W::Feat>> {
    if id >= w.feat_count()? {
        return Ok(None);
    }
    let feat = w.feat_entry(id);
    Ok(w.feat_defined(feat).then_some(feat))
}

pub fn is_jedi(class: i32) -> bool {
    matches!(class, 3..=5 | 0xb..=0x10)
}

pub fn class_table<W: Tables + ?Sized>(w: &W, class: W::Class, table: ClassTable, level: u8) -> u8 {
    if !(1..=CLASS_MAX_LEVEL).contains(&level) {
        return 0;
    }
    w.class_table_byte(class, table, level)
}

/// CSWClass::: the class's natural armor class at a level 1-60, else 0
/// Left for a class without the table (the game reads through null).
pub fn class_natural_ac<W: Tables + ?Sized>(w: &W, class: W::Class, level: i32) -> Answer<i8> {
    if !(1..=CLASS_MAX_LEVEL as i32).contains(&level) {
        return Ok(0);
    }
    w.class_natural_ac(class, level as u8).need()
}

/// CSWClass::IsSkillClassSkill(skill): for a skill below the rules' count, the
/// value its first entry in the class's skill list holds, else 0.
pub fn is_class_skill<W: Tables + ?Sized>(w: &W, class: W::Class, skill: u16) -> Answer<u32> {
    if skill >= w.skill_count()? as u16 {
        return Ok(0);
    }
    let count = w.class_skill_count(class);
    Ok((0..count).find(|&i| w.class_skill(class, i) == skill).map_or(0, |i| w.class_skill_value(class, i)))
}

/// CSWClass::: the class can use the skill - every class can (skill flag
/// bit 3), or it's one of the class's skills (whatever its entry holds).
pub fn class_can_use_skill<W: Tables + ?Sized>(w: &W, class: W::Class, skill: u16) -> Answer<bool> {
    if skill >= w.skill_count()? as u16 {
        return Ok(false);
    }
    let Some(flags) = w.skill_flags(skill)? else { return Ok(false) };
    if flags & SKILL_ALL_CLASSES != 0 {
        return Ok(true);
    }
    let count = w.class_skill_count(class);
    Ok((0..count).any(|i| w.class_skill(class, i) == skill))
}

/// CSWSCreatureStats::CalcStatModifier(score): (score - 10) / 2, rounded down.
pub fn stat_modifier(score: u8) -> i32 {
    let score = score as i32;
    if score < 10 { (score - 11) / 2 } else { (score - 10) / 2 }
}

/// CServerExoApp::GetDifficultyOption(option): CSWRules::GetDifficultyOption at the
/// module's difficulty level.
pub fn server_difficulty_option<W: Tables + Server + ?Sized>(w: &W, option: u32) -> Answer<u8> {
    let level = w.difficulty_level()?;
    w.difficulty_option(option, level)
}

/// The scaling of a creature's template (MultiplierSet), when it applies: a creature that
/// isn't a party member, with a set. None if not scaled.
pub fn multiplier_set<W: Creatures + ?Sized>(w: &W, c: W::Creature) -> Option<u8> {
    let set = w.multiplier_set(c);
    (w.party_member(c) == 0 && set != 0).then_some(set)
}

/// The level a scaled creature's multipliers apply to, as GetBaseAttackBonus and the base
/// saves take it: PCLevelAtSpawn, at least 1 (as a signed byte).
pub fn spawn_level<W: Creatures + ?Sized>(w: &W, c: W::Creature) -> i32 {
    w.level_at_spawn(c).max(1) as i8 as i32
}

/// A scaled creature's bonus from an autobalance column: the spawn level times the multiplier.
pub fn scaled_bonus<W: Tables + Creatures + ?Sized>(w: &W, c: W::Creature, set: u8, column: &[u8]) -> Answer<i32> {
    let multiplier = w.autobalance(set, column)?;
    Ok(ftol(spawn_level(w, c) as f64 * multiplier as f64))
}

/// scaling of a spawning creature's base maximum hit points (read as a
/// short; SpawnInHeartbeatPerception runs it before OnSpawn, for a creature with a MultiplierSet
/// that isn't a party member): with the spawn level (G_PC_LEVEL as a signed byte, which also
/// becomes PCLevelAtSpawn) m = max(level - 1, 1) as a signed byte, the base times
/// ftol((m - 1) x VPMult) + 1 (fild, fmul by the float), stored as a dword.
pub fn vp_scaled_hit_points(base: i16, level: i8, vp_mult: f32) -> i32 {
    let m = (level as i32 - 1).max(1) as i8 as i32;
    let k = ftol((m - 1) as f64 * vp_mult as f64);
    k.wrapping_add(1).wrapping_mul(base as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_scaling_multiplies_the_base_hit_points() {
        // The arena's Dark Jedi Master (135 base, CON +2 at level 35) at spawn level 29 with
        // VPMult 0.65: 135 x 18 = 2430, GetMaxHitPoints 2500 as the game answered.
        assert_eq!(vp_scaled_hit_points(135, 29, 0.65), 2430);
        assert_eq!(vp_scaled_hit_points(98, 29, 0.65), 98 * 18);
        // Levels 0-2 take m = 1: no scaling.
        for level in [-5, 0, 1, 2] {
            assert_eq!(vp_scaled_hit_points(40, level, 0.8), 40, "{level}");
        }
        assert_eq!(vp_scaled_hit_points(-3, 10, 0.5), -3 * 5);
    }

    #[test]
    fn stat_modifiers_round_down() {
        for score in 0..=255u8 {
            assert_eq!(stat_modifier(score), (score as i32 - 10).div_euclid(2), "{score}");
        }
    }

    #[test]
    fn jedi_classes() {
        let jedi: Vec<i32> = (-2..0x22).filter(|&c| is_jedi(c)).collect();
        assert_eq!(jedi, [3, 4, 5, 0xb, 0xc, 0xd, 0xe, 0xf, 0x10]);
    }
}
