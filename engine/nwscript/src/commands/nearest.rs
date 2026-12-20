//! The GetNearest* handler: from where the
//! target stands in its area's object list, a walk outward
//! that ranks what it wants by squared distance; and GetNearestCreature's criteria.

use super::INVALID;

/// An entry of an area's object list as the searches see it: its id, and its object's
/// position if the object exists.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub id: u32,
    pub at: Option<[f32; 3]>,
}

/// CSWSArea::GetFirstObjectIndiceByX: a binary search for the first entry whose
/// object's x is at least `x` (NaN on either side counts as below). Inner None where the
/// game's search fails: an empty list, every x below, or an entry it looks at whose object
/// is gone. Outer None: unsure (it can't take this long).
pub fn first_index_by_x(list: &[Placed], x: f32) -> Option<Option<usize>> {
    let n = list.len() as i64;
    let (mut lo, mut hi) = (0i64, n - 1);
    for _ in 0..128 {
        if !(lo < hi || lo == n - 1) {
            return Some((lo == hi).then_some(lo as usize));
        }
        let mid = (lo + hi) >> 1;
        let Some(at) = list.get(usize::try_from(mid).ok()?)?.at else { return Some(None) };
        if x <= at[0] {
            if mid == hi {
                return Some(Some(mid as usize));
            }
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    None
}

/// The walk from the target's place `start` in the list. It looks outward at offsets 1, -1,
/// -2, 2, 3, -3, -4, 4, ...; when a side runs off the list it carries on along the other one
/// only (from the offset it reached, mirrored). An entry already found or without an object is
/// passed over; one that `matches` is ranked by its squared distance to `origin` (a float),
/// after any equally near. Once nth have been found, a match whose squared x distance alone is
/// beyond the nth nearest so far ends the search on its side (it is still ranked) - and the
/// step after that skips the mirrored offset on the other side, as the game's does. The nth
/// nearest found's id, or OBJECT_INVALID; None where `matches` is unsure.
pub fn walk(list: &[Placed], origin: [f32; 3], start: usize, nth: usize, mut matches: impl FnMut(usize) -> Option<bool>) -> Option<u32> {
    if nth == 0 {
        return None;
    }
    let (n, start) = (list.len() as i64, start as i64);
    let (mut ids, mut squares): (Vec<u32>, Vec<f32>) = (Vec::new(), Vec::new());
    let (mut k, mut up_done, mut down_done) = (1i64, false, false);
    for _ in 0..4 * n + 16 {
        if up_done && down_done {
            return Some(ids.get(nth - 1).copied().unwrap_or(INVALID));
        }
        let i = start + k;
        if i < 0 {
            down_done = true;
            k = k.abs();
            continue;
        }
        if i >= n {
            up_done = true;
            k = -k.abs();
            continue;
        }
        let entry = list[i as usize];
        if let Some(at) = entry.at
            && !ids.contains(&entry.id)
            && matches(i as usize)?
        {
            let d: [f32; 3] = std::array::from_fn(|j| super::sub(at[j], origin[j]));
            let square = super::dot_self(d);
            if squares.len() >= nth && (squares[nth - 1] as f64) < d[0] as f64 * d[0] as f64 {
                if k > 0 {
                    up_done = true;
                    k = -k.abs();
                } else {
                    down_done = true;
                    k = k.abs();
                }
            }
            // After every one at most as far (a NaN on either side stops it).
            let place = squares
                .iter()
                .position(|s| !matches!(s.partial_cmp(&square), Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)))
                .unwrap_or(squares.len());
            squares.insert(place, square);
            ids.insert(place, entry.id);
        }
        k = step(k, up_done || down_done);
    }
    None
}

/// The handler's next offset: while both sides are open it alternates in pairs (1, -1, -2, 2,
/// 3, -3, ...); after one closes it moves on outward.
pub fn step(k: i64, one_side_done: bool) -> i64 {
    if k.abs() % 2 == (k > 0) as i64 && !one_side_done { -k } else { k + k.signum() }
}

/// GetNearestCreature's criterion types (CREATURE_TYPE_*), dispatched by a jump table at
/// . IS_ALIVE (4) does nothing there: dead creatures are always passed over.
pub const CRITERION_RACE: i32 = 0;
pub const CRITERION_PLAYER_CHAR: i32 = 1;
pub const CRITERION_CLASS: i32 = 2;
pub const CRITERION_REPUTATION: i32 = 3;
pub const CRITERION_IS_ALIVE: i32 = 4;
pub const CRITERION_HAS_SPELL_EFFECT: i32 = 5;
pub const CRITERION_NO_SPELL_EFFECT: i32 = 6;
pub const CRITERION_PERCEPTION: i32 = 7;
/// A criterion with either part -1 is not applied.
pub const NO_CRITERION: i32 = -1;
/// The stats' class when it has none.
pub const CLASS_INVALID: i32 = 0xff;

/// CREATURE_TYPE_CLASS: one of the stats' first three class slots (as many as it has), or
/// 0xff for a creature with none.
pub fn classes_include(count: u8, class: impl Fn(usize) -> u8, value: i32) -> bool {
    if count == 0 {
        return value == CLASS_INVALID;
    }
    (0..(count as usize).min(3)).any(|i| class(i) as i32 == value)
}

/// CREATURE_TYPE_PERCEPTION's PERCEPTION_* as (seen, heard) wanted - 1 yes, 0 no, 2 either -
/// by the jump table at; other values take either.
pub fn perception_wanted(value: i32) -> (u8, u8) {
    match value {
        0 => (1, 1),
        1 => (0, 0),
        2 => (0, 1),
        3 => (1, 0),
        4 => (2, 0),
        5 => (2, 1),
        6 => (0, 2),
        7 => (1, 2),
        _ => (2, 2),
    }
}

/// What the criteria ask of a candidate creature (each None: unsure, the answer left to the
/// game). They are asked lazily, in the game's order.
pub trait Candidate {
    /// The rules' "any race" value.
    fn any_race(&self) -> Option<i32>;
    fn race(&self) -> Option<i32>;
    /// The stats' IsPC.
    fn is_pc(&self) -> Option<i32>;
    /// The stats' class count and the class in slot `i`.
    fn class_count(&self) -> Option<u8>;
    fn class(&self, i: usize) -> Option<u8>;
    /// Its reputation of the search's target (GetReputation).
    fn reputation(&self) -> Option<i32>;
    /// An effect from the spell on it.
    fn has_spell_effect(&self, spell: i32) -> Option<bool>;
    /// The target creature's perception of it as (seen, heard) bits; inner None when the
    /// target isn't a creature (the criterion then leaves the answer as it was).
    fn perceived(&self) -> Option<Option<(u8, u8)>>;
    /// Dead (the virtual GetIsDead), or a party member at 0 hit points or below.
    fn gone(&self) -> Option<bool>;
}

/// Whether a candidate meets GetNearestCreature's criteria, applied in order until one fails:
/// the race (the first criterion's value - whichever criterion this is - is checked against
/// the rules' "any race" and the one after it first), whether it's the PC, a class, its
/// reputation of the target (friend 90+, enemy 10-, neutral between; other values leave the
/// answer as it was), a spell's effect on it or not, and the target's perception of it.
/// Criterion 4 leaves it as it was too, and with no criterion applied the answer is no. Then,
/// whatever the answer, a dead one (or a party member at 0 or below) never matches.
pub fn creature_matches<C: Candidate + ?Sized>(c: &C, criteria: &[(i32, i32); 3]) -> Option<bool> {
    let first_value = criteria[0].1;
    let mut matched = false;
    for &(kind, value) in criteria {
        if kind == NO_CRITERION || value == NO_CRITERION {
            continue;
        }
        matched = match kind {
            CRITERION_RACE => {
                let any = c.any_race()?;
                if first_value == any {
                    true
                } else if first_value == any + 1 {
                    false
                } else {
                    c.race()? == value
                }
            }
            CRITERION_PLAYER_CHAR => c.is_pc()? == value,
            CRITERION_CLASS => {
                let count = c.class_count()?;
                let classes: Vec<u8> = (0..(count as usize).min(3)).map(|i| c.class(i)).collect::<Option<_>>()?;
                classes_include(count, |i| classes[i], value)
            }
            CRITERION_REPUTATION if (0..=2).contains(&value) => {
                let rep = c.reputation()?;
                match value {
                    0 => rep >= 90,
                    1 => rep <= 10,
                    _ => rep > 10 && rep < 90,
                }
            }
            CRITERION_REPUTATION | CRITERION_IS_ALIVE => matched,
            CRITERION_HAS_SPELL_EFFECT => c.has_spell_effect(value)?,
            CRITERION_NO_SPELL_EFFECT => !c.has_spell_effect(value)?,
            CRITERION_PERCEPTION => match c.perceived()? {
                None => matched,
                Some((seen, heard)) => {
                    let (seen_wanted, heard_wanted) = perception_wanted(value);
                    (seen_wanted == 2 || seen == seen_wanted) && (heard_wanted == 2 || heard == heard_wanted)
                }
            },
            _ => false,
        };
        if !matched {
            break;
        }
    }
    Some(matched && !c.gone()?)
}

#[cfg(test)]
mod tests {
    use super::super::kind_in_mask;
    use super::*;

    fn placed(id: u32, at: [f32; 3]) -> Placed {
        Placed { id, at: Some(at) }
    }

    #[test]
    fn steps_alternate_in_pairs_then_go_outward() {
        let mut k = 1;
        let mut seen = vec![k];
        for _ in 0..8 {
            k = step(k, false);
            seen.push(k);
        }
        assert_eq!(seen, [1, -1, -2, 2, 3, -3, -4, 4, 5]);
        assert_eq!(step(3, true), 4);
        assert_eq!(step(-3, true), -4);
    }

    #[test]
    fn ranks_by_squared_distance_after_equals() {
        // The target is entry 2; entry 5 has no object.
        let list = [
            placed(10, [-3.0, 0.0, 0.0]),
            placed(11, [-1.0, 5.0, 0.0]),
            placed(12, [0.0, 0.0, 0.0]),
            placed(13, [1.0, 1.0, 0.0]),
            placed(14, [2.0, 0.0, 0.0]),
            Placed { id: 15, at: None },
            placed(16, [6.0, 0.0, 0.0]),
        ];
        let all = |_| Some(true);
        assert_eq!(walk(&list, [0.0; 3], 2, 1, all), Some(13));
        assert_eq!(walk(&list, [0.0; 3], 2, 2, all), Some(14));
        assert_eq!(walk(&list, [0.0; 3], 2, 3, all), Some(10));
        assert_eq!(walk(&list, [0.0; 3], 2, 9, all), Some(INVALID));
        assert_eq!(walk(&list, [0.0; 3], 2, 1, |i| Some(i == 0 || i == 6)), Some(10));
        assert_eq!(walk(&list, [0.0; 3], 2, 1, |_| Some(false)), Some(INVALID));
        assert_eq!(walk(&list, [0.0; 3], 2, 1, |i| (i != 1).then_some(true)), None);
        assert_eq!(walk(&list, [0.0; 3], 2, 0, all), None);

        let ring = [
            placed(21, [0.0, 10.0, 0.0]),
            placed(22, [0.0, 10.0, 0.0]),
            placed(23, [0.0, 0.0, 0.0]),
            placed(24, [0.0, 10.0, 0.0]),
            placed(25, [0.0, 10.0, 0.0]),
        ];
        let found: Vec<u32> = (1..=5).map(|n| walk(&ring, [0.0; 3], 2, n, all).unwrap()).collect();
        assert_eq!(found, [24, 22, 21, 25, INVALID]);
        let twice = [placed(31, [-1.0, 0.0, 0.0]), placed(32, [0.0, 0.0, 0.0]), placed(31, [-1.0, 0.0, 0.0])];
        assert_eq!(walk(&twice, [0.0; 3], 1, 2, all), Some(INVALID));
    }

    #[test]
    fn skips_the_mirrored_offset_after_closing_a_side() {
        let list = [
            placed(20, [-1.0, 0.0, 0.0]),
            placed(21, [0.0, 10.0, 0.0]),
            placed(22, [0.0, 10.0, 0.0]),
            placed(23, [0.0, 0.0, 0.0]),
            placed(24, [0.0, 10.0, 0.0]),
            placed(25, [0.0, 10.0, 0.0]),
            placed(26, [11.0, 0.0, 0.0]),
        ];
        assert_eq!(walk(&list, [0.0; 3], 3, 1, |_| Some(true)), Some(24));
        assert_eq!(walk(&list[..6], [0.0; 3], 3, 1, |_| Some(true)), Some(20));
    }

    #[test]
    fn first_index_by_x_is_the_games_lower_bound() {
        let list: Vec<Placed> = [1.0, 2.0, 2.0, 3.0, 5.0].iter().enumerate().map(|(i, &x)| placed(i as u32, [x, 0.0, 0.0])).collect();
        let at = |x: f32| first_index_by_x(&list, x).unwrap();
        assert_eq!([at(0.0), at(1.0), at(2.0), at(2.5), at(4.0), at(5.0)], [Some(0), Some(0), Some(1), Some(3), Some(4), Some(4)]);
        assert_eq!(at(6.0), None);
        assert_eq!(at(f32::NAN), None);
        assert_eq!(first_index_by_x(&[], 0.0), Some(None));
        assert_eq!(first_index_by_x(&list[..1], 1.0), Some(Some(0)));
        let mut gone = list.clone();
        gone[2].at = None;
        assert_eq!(first_index_by_x(&gone, 2.0), Some(None));
    }

    #[test]
    fn criteria_tables() {
        assert!(kind_in_mask(0x1, 5));
        assert!(!kind_in_mask(0x1, 6));
        assert!(kind_in_mask(0x7fff, 4));
        assert!(kind_in_mask(-1, 3));
        assert!(!kind_in_mask(0x7ffe, 15));
        let classes = |c: [u8; 3]| move |i: usize| c[i];
        assert!(classes_include(0, classes([0; 3]), 255));
        assert!(!classes_include(0, classes([0; 3]), 0));
        assert!(classes_include(2, classes([3, 5, 9]), 5));
        assert!(!classes_include(2, classes([3, 5, 9]), 9));
        let wanted: Vec<(u8, u8)> = (0..=8).map(perception_wanted).collect();
        assert_eq!(wanted, [(1, 1), (0, 0), (0, 1), (1, 0), (2, 0), (2, 1), (0, 2), (1, 2), (2, 2)]);
    }

    struct Fake {
        pc: i32,
        dead: bool,
        perceived: Option<(u8, u8)>,
    }

    impl Candidate for Fake {
        fn any_race(&self) -> Option<i32> {
            Some(28)
        }
        fn race(&self) -> Option<i32> {
            Some(6)
        }
        fn is_pc(&self) -> Option<i32> {
            Some(self.pc)
        }
        fn class_count(&self) -> Option<u8> {
            Some(1)
        }
        fn class(&self, _: usize) -> Option<u8> {
            Some(3)
        }
        fn reputation(&self) -> Option<i32> {
            None
        }
        fn has_spell_effect(&self, _: i32) -> Option<bool> {
            Some(false)
        }
        fn perceived(&self) -> Option<Option<(u8, u8)>> {
            Some(self.perceived)
        }
        fn gone(&self) -> Option<bool> {
            Some(self.dead)
        }
    }

    #[test]
    fn criteria_apply_in_order_until_one_fails() {
        let pc = Fake { pc: 1, dead: false, perceived: Some((1, 0)) };
        // PLAYER_CHAR 1, then PERCEPTION seen (3): both hold.
        assert_eq!(creature_matches(&pc, &[(1, 1), (7, 3), (-1, -1)]), Some(true));
        // A failed first criterion stops before the unsure reputation.
        assert_eq!(creature_matches(&pc, &[(1, 0), (3, 1), (-1, -1)]), Some(false));
        assert_eq!(creature_matches(&pc, &[(1, 1), (3, 1), (-1, -1)]), None);
        // No criterion: no; dead: never.
        assert_eq!(creature_matches(&pc, &[(-1, -1); 3]), Some(false));
        let dead = Fake { pc: 1, dead: true, perceived: None };
        assert_eq!(creature_matches(&dead, &[(1, 1), (-1, -1), (-1, -1)]), Some(false));
        // The race criterion's "any race" is checked against the first criterion's value.
        assert_eq!(creature_matches(&pc, &[(0, 28), (-1, -1), (-1, -1)]), Some(true));
        assert_eq!(creature_matches(&pc, &[(0, 29), (-1, -1), (-1, -1)]), Some(false));
        assert_eq!(creature_matches(&pc, &[(0, 6), (-1, -1), (-1, -1)]), Some(true));
        // A target that isn't a creature leaves the perception criterion's answer as it was.
        let unseen = Fake { pc: 1, dead: false, perceived: None };
        assert_eq!(creature_matches(&unseen, &[(1, 1), (7, 0), (-1, -1)]), Some(true));
    }
}
