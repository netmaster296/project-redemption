//! The C runtime's rand as the engine functions use it. The game's thread has one seed (in
//! its per-thread data) that everything shares: scripts' Random and dice, heartbeat intervals,
//! perception timers, combat rolls.

/// MSVC's rand: the next seed, and the value (0..=0x7fff).
pub fn rand_step(seed: u32) -> (u32, i32) {
    let next = seed.wrapping_mul(0x343fd).wrapping_add(0x269ec3);
    (next, (next >> 16 & 0x7fff) as i32)
}

/// Random(n): rand % n, negated for a negative n; 0 and no roll (the seed
/// unchanged: None) for 0.
pub fn random(seed: u32, max: i32) -> (Option<u32>, i32) {
    if max == 0 {
        return (None, 0);
    }
    let (next, r) = rand_step(seed);
    let value = r % max;
    (Some(next), if max < 0 { value.wrapping_neg() } else { value })
}

/// d2..d100(n): CSWRules::RollDice - max(n, 1) as a byte of rolls, each
/// rand % sides + 1, summed in 16 bits. The seed after (None when no roll was made: 256
/// dice are 0 rolls) and the total.
pub fn dice(seed: u32, count: i32, sides: i32) -> (Option<u32>, i32) {
    let rolls = count.max(1) as u8;
    let mut seed = seed;
    let mut total = 0u16;
    for _ in 0..rolls {
        let (next, r) = rand_step(seed);
        seed = next;
        total = total.wrapping_add((r % sides + 1) as u16);
    }
    ((rolls != 0).then_some(seed), total as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rand_matches_msvc() {
        // srand(1): 41, 18467, 6334.
        let (mut seed, mut values) = (1, Vec::new());
        for _ in 0..3 {
            let (next, r) = rand_step(seed);
            seed = next;
            values.push(r);
        }
        assert_eq!(values, [41, 18467, 6334]);
        assert_eq!(random(1, 10), (Some(rand_step(1).0), 1));
        assert_eq!(random(1, -10), (Some(rand_step(1).0), -1));
        assert_eq!(random(1, 0), (None, 0));
        assert_eq!(dice(1, 0, 6), (Some(rand_step(1).0), 41 % 6 + 1));
        assert_eq!(dice(1, 256, 6), (None, 0));
    }
}
