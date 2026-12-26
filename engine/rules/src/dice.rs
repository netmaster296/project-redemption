//! Dice (rules batch 2): CSWRules::RollDice from MSVC's rand and its per-thread seed, the
//! difficulty setting's adjustment of damage, and the unarmed damage roll.

use crate::tables::{multiplier_set, server_difficulty_option, spawn_level};
use crate::*;

/// MSVC's rand: the next seed, and the value (0..=0x7fff).
pub fn rand_step(seed: u32) -> (u32, i32) {
    let next = seed.wrapping_mul(0x343fd).wrapping_add(0x269ec3);
    (next, (next >> 16 & 0x7fff) as i32)
}

/// `count` rolls of a die with `sides` from this seed: the new seed and the total (16 bits, as
/// the game sums it).
pub fn roll(mut seed: u32, count: u8, sides: u8) -> (u32, u16) {
    if count == 0 || sides == 0 {
        return (seed, 0);
    }
    let mut total = 0u16;
    for _ in 0..count {
        let (next, r) = rand_step(seed);
        seed = next;
        total = total.wrapping_add((r % sides as i32 + 1) as u16);
    }
    (seed, total)
}

/// TSL_RAND_TRACE set: each rand a rule or combat function draws, with the source line that
/// drew it (a diagnostic for replays whose rand use differs from the game's).
#[track_caller]
pub fn trace_rand(count: u8) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("TSL_RAND_TRACE").is_some()) {
        let at = std::panic::Location::caller();
        eprintln!("rand {count} at {}:{}", at.file(), at.line());
    }
}

/// CSWRules::RollDice(count, sides): `count` times rand % sides + 1, summed in 16
/// bits. A die of no sides divides by zero in the game: left to it.
#[track_caller]
pub fn roll_dice<W: Server + ?Sized>(w: &mut W, count: u8, sides: u8) -> Answer<u16> {
    if count == 0 || sides == 0 {
        return Ok(0);
    }
    let seed = w.rand_seed()?;
    w.may_write_rand_seed();
    trace_rand(count);
    let (seed, total) = roll(seed, count, sides);
    w.set_rand_seed(seed);
    Ok(total)
}

/// rand as the game calls it: the next value from a seed that's advanced in place.
fn next_rand(seed: &mut u32) -> i32 {
    let (next, r) = rand_step(*seed);
    *seed = next;
    r
}

/// CSWRules::: the difficulty
/// setting's damage adjustment, on a seed. Damage a PC deals to a non-dying target (the caller
/// passes MinPCDamagePercent): at least `percent` of the maximum - unless that's the maximum
/// itself, the roll plus a random share from `percent` up to 100 of the maximum, at most the
/// maximum. Damage an NPC deals to a dying-flagged target (MaxNPCDamagePercent): below 100
/// the roll less (100 - percent)% of the maximum, at least 1; above 100, the roll plus a random
/// share up to (percent - 100)% of the maximum. A percent of 0 changes nothing. Left where the
/// game would divide by zero.
pub fn difficulty_damage_on(seed: &mut u32, roll: i32, maximum: i32, pc: i32, npc: i32, percent: i32) -> Answer<i32> {
    if pc == 1 {
        if percent == 0 {
            return Ok(roll);
        }
        if percent.wrapping_mul(maximum) / 100 == maximum {
            return Ok(maximum);
        }
        let range = 100i32.wrapping_sub(percent);
        if range == 0 {
            return Err(Left);
        }
        let share = (next_rand(seed) % range).wrapping_add(percent);
        return Ok((share.wrapping_mul(maximum) / 100).wrapping_add(roll).min(maximum));
    }
    if npc == 1 && percent != 0 {
        if percent < 100 {
            return Ok(roll.wrapping_sub(100i32.wrapping_sub(percent).wrapping_mul(maximum) / 100).max(1));
        }
        if percent != 100 {
            let range = percent.wrapping_sub(100);
            return Ok(((next_rand(seed) % range).wrapping_mul(maximum) / 100).wrapping_add(roll));
        }
    }
    Ok(roll)
}

/// The hooked : the adjustment from rand's seed, which
/// it advances when it rolls.
pub fn difficulty_damage<W: Server + ?Sized>(w: &mut W, roll: i32, maximum: i32, pc: i32, npc: i32, percent: i32) -> Answer<i32> {
    let before = w.rand_seed()?;
    let mut seed = before;
    let value = difficulty_damage_on(&mut seed, roll, maximum, pc, npc, percent)?;
    w.may_write_rand_seed();
    if seed != before {
        w.set_rand_seed(seed);
    }
    Ok(value)
}

/// : an unarmed damage roll - 1d4 ( and always
/// say 1 and 4), times (DamageMult × the spawn level less 1, truncated, + 1) for a scaled
/// creature, through the difficulty adjustment (MinPCDamagePercent for a PC hitting a creature
/// that isn't flagged dying, MaxNPCDamagePercent for anyone else hitting a flagged one).
pub fn unarmed_damage<W: World + ?Sized>(w: &mut W, s: W::Stats, target: Option<W::Object>) -> Answer<i32> {
    let creature = w.stats_creature(s).need()?;
    let (sides, count) = (4u8, 1u8);
    let maximum = sides as i32 * count as i32;
    let before = w.rand_seed()?;
    let (mut seed, rolled) = roll(before, count, sides);
    let mut damage = rolled as i32;
    let (mut pc, mut npc, mut percent) = (0, 0, 100);
    if let Some(target) = target
        && let Some(victim) = w.object_creature(target)?
    {
        let is_pc = w.is_pc(s);
        let dying = w.dying(victim);
        w.difficulty_level()?;
        if is_pc == 1 && dying == 0 {
            pc = 1;
            percent = server_difficulty_option(w, 3)? as i32;
        } else if is_pc == 0 && dying == 1 {
            npc = 1;
            percent = server_difficulty_option(w, 4)? as i32;
        }
    }
    if let Some(set) = multiplier_set(w, creature) {
        let multiplier = w.autobalance(set, b"DamageMult")?;
        let level = (spawn_level(w, creature) - 1) as f64;
        damage = (ftol(level * multiplier as f64).wrapping_add(1)).wrapping_mul(damage);
    }
    let value = difficulty_damage_on(&mut seed, damage, maximum, pc, npc, percent)?;
    w.may_write_rand_seed();
    w.set_rand_seed(seed);
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dice_follow_msvc_rand() {
        // srand(1): the first rand values are 41, 18467, 6334.
        let (seed, r) = rand_step(1);
        assert_eq!(r, 41);
        let (seed, r) = rand_step(seed);
        assert_eq!(r, 18467);
        assert_eq!(rand_step(seed).1, 6334);
        // 3d6 from seed 1: 41 % 6 + 1, 18467 % 6 + 1, 6334 % 6 + 1.
        assert_eq!(roll(1, 3, 6).1, (41 % 6 + 1 + 18467 % 6 + 1 + 6334 % 6 + 1) as u16);
        assert_eq!(roll(1, 0, 6), (1, 0));
        // Zero-sided dice from malformed 2DAs/mods must return 0 without panicking.
        assert_eq!(roll(1, 3, 0), (1, 0));
        assert_eq!(roll(1, 0, 0), (1, 0));
    }

    #[test]
    fn difficulty_damage_follows_the_game() {
        let mut seed = 1;
        // Nothing to adjust: no rand call.
        assert_eq!(difficulty_damage_on(&mut seed, 3, 8, 0, 0, 50), Ok(3));
        assert_eq!(difficulty_damage_on(&mut seed, 3, 8, 1, 0, 0), Ok(3));
        assert_eq!(difficulty_damage_on(&mut seed, 3, 8, 1, 0, 100), Ok(8));
        assert_eq!(seed, 1);
        // A PC at 50%: rand 41 % 50 + 50 = 91; 91 * 8 / 100 = 7; 7 + 3 capped at 8.
        assert_eq!(difficulty_damage_on(&mut seed, 3, 8, 1, 0, 50), Ok(8));
        assert_eq!(seed, rand_step(1).0);
        // An NPC at 75%: 3 - 25 * 8 / 100 = 1; at 50%: 3 - 4, at least 1.
        let mut seed = 1;
        assert_eq!(difficulty_damage_on(&mut seed, 3, 8, 0, 1, 75), Ok(1));
        assert_eq!(difficulty_damage_on(&mut seed, 10, 20, 0, 1, 50), Ok(1));
        assert_eq!(difficulty_damage_on(&mut seed, 10, 20, 0, 1, 100), Ok(10));
        assert_eq!(seed, 1);
        // Above 100: 41 % 50 * 20 / 100 + 10 = 18.
        assert_eq!(difficulty_damage_on(&mut seed, 10, 20, 0, 1, 150), Ok(18));
        // Integer division truncates toward zero, as idiv does.
        let mut seed = 1;
        assert_eq!(difficulty_damage_on(&mut seed, -10, 7, 0, 1, 50), Ok(1));
    }
}
