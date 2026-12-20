//! Script routines on creatures and the objects around them (srv-cre-script-creatures): the
//! handlers' rules over small traits, which legacy-hook (world/batch19.rs) implements over the
//! game's memory and tsl-sim over its world.
//!
//! - **SetForcePowerUnsuccessful**: its handler pops two objects, but nwscript.nss
//! gives it (int, object): the first pop finds the int on top
//! (CVirtualMachineStack::SetStackPointer checks the slot's type, 6) and fails, so every call
//! ends the script with -2001 and writes nothing (`FORCE_POWER_UNSUCCESSFUL_FAILS`).
//! - **GetRandomDestination**: `random_destination` over `Destinations`.

use super::INVALID;
use super::kind;

/// CSWSObject: maximum and current hit points, kept alive.
pub const SWS_MAX_HIT_POINTS: usize = 0xe4;
pub const SWS_CURRENT_HIT_POINTS: usize = 0xe0;
pub const SWS_MIN_ONE_HP: usize = 0x22c;

pub fn exiting_field(kind_byte: u8) -> Option<usize> {
    Some(match kind_byte {
        kind::MODULE => 0x170,
        kind::AREA => 0x1dc,
        kind::TRIGGER => 0x2e0,
        kind::AREA_OF_EFFECT => 0x294,
        kind::ENCOUNTER => 0x324,
        _ => return None,
    })
}

/// GetExitingObject: `self_valid` is the commands' +4 == 1, `kind_of_self` OBJECT_SELF's
/// type byte (None: no such object), `exiting` reads the field `exiting_field` names (None:
/// unsure; Some(None): the cast gave null).
pub fn exiting_object(self_valid: bool, kind_of_self: Option<u8>, exiting: impl FnOnce(usize) -> Option<Option<u32>>) -> Option<u32> {
    if !self_valid {
        return Some(INVALID);
    }
    let Some(field) = kind_of_self.and_then(exiting_field) else { return Some(INVALID) };
    Some(exiting(field)?.unwrap_or(INVALID))
}

/// as GetHasFeatEffect uses it: `feat_spell` the feat's +4 (None: GetFeat gave null)
/// `effect_spells` the object's effects' spell ids in list order (None: no CSWSObject, 0).
pub fn has_feat_effect(feat_spell: Option<u32>, effect_spells: Option<&[u32]>) -> i32 {
    let (Some(spell), Some(effects)) = (feat_spell, effect_spells) else { return 0 };
    // `(spell & 0xffff) != 0xffffffff` is always true: a feat without a spell (0xffff) matches an
    // effect whose id is 0xffff.
    effects.contains(&(spell & 0xffff)) as i32
}

/// SetMaxHitPoints' writes on a CSWSObject, in order: (offset, value).
pub fn max_hit_points_writes(hit_points: i32, min_one_hp: bool) -> Vec<(usize, i32)> {
    let mut out = vec![(SWS_MAX_HIT_POINTS, hit_points), (SWS_CURRENT_HIT_POINTS, hit_points)];
    if min_one_hp && hit_points < 1 {
        out.push((SWS_CURRENT_HIT_POINTS, 1));
    }
    out
}

/// SetForcePowerUnsuccessful's answer: the handler's failure code, which ends the
/// script; nothing is popped or written.
pub const FORCE_POWER_UNSUCCESSFUL_FAILS: i32 = -2001;

/// CSWSCreature: its attacker list (a CExoArrayList<DWORD>*), the list's cursor, and its attack
/// target.
pub const CREATURE_ATTACKERS: usize = 0x11a4;
pub const CREATURE_ATTACKER_CURSOR: usize = 0x11a8;
pub const CREATURE_ATTACK_TARGET: usize = 0x548;

/// new list: the ids of the area's creature list (in order, each one that is a
/// creature: `target` is Some) whose attack target is `me`.
pub fn attackers(me: u32, area_creatures: &[(u32, Option<u32>)]) -> Vec<u32> {
    area_creatures.iter().filter(|(_, target)| *target == Some(me)).map(|&(id, _)| id).collect()
}

/// cursor: the next one while the cursor is inside a list (`count` None: no
/// list), else unchanged (None).
pub fn next_attacker_cursor(count: Option<i32>, cursor: i32) -> Option<i32> {
    let count = count?;
    (cursor < count).then(|| cursor.wrapping_add(1))
}

/// What GetFirstAttacker / GetNextAttacker push: always OBJECT_INVALID.
pub const ATTACKER_PUSHED: u32 = INVALID;

/// What one of the SetEncounter* routines does to an encounter.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EncounterChange {
    Active(i32),
    SpawnsMax(i32),
    SpawnsCurrent(i32),
    Difficulty(i32),
}

/// CSWSEncounter fields the handler writes.
pub const ENCOUNTER_ACTIVE: usize = 0x278;
pub const ENCOUNTER_SPAWNS_MAX: usize = 0x304;
pub const ENCOUNTER_SPAWNS_CURRENT: usize = 0x308;
pub const ENCOUNTER_DIFFICULTY: usize = 0x288;

/// The handler's choice by routine number (0x115, 0x117, 0x119, 0x128); None for another.
pub fn encounter_change(routine: u16, value: i32) -> Option<EncounterChange> {
    Some(match routine {
        277 => EncounterChange::Active(value),
        279 => EncounterChange::SpawnsMax(value),
        281 => EncounterChange::SpawnsCurrent(value),
        296 => EncounterChange::Difficulty(value),
        _ => return None,
    })
}

/// new : None (unchanged) for a row outside a table that is there; else the
/// row's VALUE as a float (0.0 when it can't be read, or without the table) truncated by
/// `float-to-int`. `rows` is the table's row count (None: no
/// table), `value` the cell.
pub fn encounter_difficulty(rows: Option<i32>, row: i32, value: impl FnOnce() -> Option<f32>) -> Option<i32> {
    let mut v = 0.0f32;
    if let Some(rows) = rows {
        if row >= rows || row < 0 {
            return None;
        }
        if let Some(cell) = value() {
            v = cell;
        }
    }
    let x = v as f64;
    Some(if x.is_nan() || x >= 2147483648.0 || x <= -2147483649.0 { i32::MIN } else { x.trunc() as i32 })
}

/// What GetRandomDestination asks of the world, in the order it asks.
pub trait Destinations {
    /// The C runtime's rand.
    fn rand(&mut self) -> i32;
    /// CSWSArea::ComputeHeight(point, 1, 0, 0) on the creature's area, stored as a float. None:
    /// unsure.
    fn compute_height(&mut self, point: [f32; 3]) -> Option<f32>;
    /// CSWSArea::TestDirectLine(from, to, the walker's radius (+4), height, 0, 0) == 1
    /// . None: unsure.
    fn direct_line_clear(&mut self, from: [f32; 3], to: [f32; 3]) -> Option<bool>;
}

/// Why GetRandomDestination's lift declines.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Declined {
    /// A radius whose double is 0: the game divides by zero.
    ZeroSpan,
    /// The world couldn't answer a step.
    Unsure,
}

/// GetRandomDestination for a creature at `at` in an area: a point `rand % 2r - r`
/// off in x then y (each added to the position at double precision, stored as a float), its z
/// ComputeHeight's; then up to 22 tries: a clear direct line from the creature answers the point
/// else the length (the point's distance to start with) times 0.75, and once below 2.5 the
/// direction turned by rand % 3 (0: reversed; 1: up x direction; 2: its reverse) and the length
/// back to the first; the next point the direction times the length plus the position. A length
/// below 1 (NaN goes on) or the tries used up answers the position. (A creature without an area
/// or no creature, answers (0, 0, 0) before any of this: the caller's.)
pub fn random_destination<D: Destinations + ?Sized>(d: &mut D, at: [f32; 3], radius: i32) -> Result<[f32; 3], Declined> {
    let span = radius.wrapping_shl(1);
    if span == 0 {
        return Err(Declined::ZeroSpan);
    }
    let offset = |d: &mut D, from: f32| -> f32 {
        let draw = d.rand().wrapping_rem(span).wrapping_sub(radius);
        (draw as f64 + from as f64) as f32
    };
    let x = offset(d, at[0]);
    let y = offset(d, at[1]);
    let mut point = [x, y, 0.0];
    point[2] = d.compute_height(point).ok_or(Declined::Unsure)?;
    let diff = [super::sub(point[0], at[0]), super::sub(point[1], at[1]), super::sub(point[2], at[2])];
    let full = crate::builtins::magnitude(diff);
    let mut direction = crate::builtins::normalize(diff);
    let mut length = full;
    // The counter starts at 0x14; the loop goes on while it was not below 0 before its decrement.
    let mut tries: i32 = 0x14;
    loop {
        if d.direct_line_clear(at, point).ok_or(Declined::Unsure)? {
            return Ok(point);
        }
        length = (length as f64 * 0.75) as f32;
        if length < 2.5 {
            // up (0, 0, 1) crossed with the direction.
            let turned = |v: [f32; 3]| -> [f32; 3] {
                let [x, y, z] = v.map(f64::from);
                [(z * 0.0 - y * 1.0) as f32, (x * 1.0 - z * 0.0) as f32, (y * 0.0 - x * 0.0) as f32]
            };
            match d.rand() % 3 {
                0 => direction = direction.map(|c| -c),
                1 => direction = turned(direction),
                _ => direction = turned(direction).map(|c| -c),
            }
            length = full;
        }
        point = [0, 1, 2].map(|i| ((length * direction[i]) as f64 + at[i] as f64) as f32);
        if length < 1.0 {
            return Ok(at);
        }
        let before = tries;
        tries = tries.wrapping_sub(1);
        if before < 0 {
            return Ok(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::random::rand_step;

    #[test]
    fn the_exiting_object_by_type() {
        let field = |f: usize| Some(Some(f as u32));
        assert_eq!(exiting_object(true, Some(kind::MODULE), field), Some(0x170));
        assert_eq!(exiting_object(true, Some(kind::AREA), field), Some(0x1dc));
        assert_eq!(exiting_object(true, Some(kind::TRIGGER), field), Some(0x2e0));
        assert_eq!(exiting_object(true, Some(kind::AREA_OF_EFFECT), field), Some(0x294));
        assert_eq!(exiting_object(true, Some(kind::ENCOUNTER), field), Some(0x324));
        // Creatures, doors, placeables and the rest: none.
        for k in [kind::CREATURE, kind::ITEM, kind::PLACEABLE, kind::DOOR, kind::WAYPOINT, kind::STORE, kind::SOUND] {
            assert_eq!(exiting_object(true, Some(k), |_| panic!("no read")), Some(INVALID));
        }
        assert_eq!(exiting_object(true, None, |_| panic!("no read")), Some(INVALID));
        assert_eq!(exiting_object(false, Some(kind::TRIGGER), |_| panic!("no read")), Some(INVALID));
        // A cast that gives null.
        assert_eq!(exiting_object(true, Some(kind::TRIGGER), |_| Some(None)), Some(INVALID));
        assert_eq!(exiting_object(true, Some(kind::TRIGGER), |_| None), None);
    }

    #[test]
    fn a_feats_spell_among_the_effects() {
        assert_eq!(has_feat_effect(Some(0x0003_002a), Some(&[7, 0x2a])), 1);
        assert_eq!(has_feat_effect(Some(0x2a), Some(&[7])), 0);
        assert_eq!(has_feat_effect(None, Some(&[0x2a])), 0);
        assert_eq!(has_feat_effect(Some(0x2a), None), 0);
        assert_eq!(has_feat_effect(Some(0xffff_ffff), Some(&[0xffff])), 1);
        assert_eq!(has_feat_effect(Some(0xffff_ffff), Some(&[0xffff_ffff])), 0);
    }

    #[test]
    fn max_hit_points_set_the_current_too() {
        assert_eq!(max_hit_points_writes(40, false), vec![(0xe4, 40), (0xe0, 40)]);
        assert_eq!(max_hit_points_writes(40, true), vec![(0xe4, 40), (0xe0, 40)]);
        // Kept alive: the current is set to the number first, then to 1.
        assert_eq!(max_hit_points_writes(0, true), vec![(0xe4, 0), (0xe0, 0), (0xe0, 1)]);
        assert_eq!(max_hit_points_writes(-5, false), vec![(0xe4, -5), (0xe0, -5)]);
    }

    #[test]
    fn attackers_and_the_cursor() {
        let list = [(0x10, Some(0x20)), (0x11, Some(0x21)), (0x12, None), (0x13, Some(0x20))];
        assert_eq!(attackers(0x20, &list), vec![0x10, 0x13]);
        assert_eq!(attackers(0x99, &list), Vec::<u32>::new());
        // A creature that isn't there (no creature) never matches, even one aiming at nothing.
        assert_eq!(attackers(INVALID, &[(0x12, None)]), Vec::<u32>::new());
        assert_eq!(next_attacker_cursor(Some(2), 1), Some(2));
        assert_eq!(next_attacker_cursor(Some(2), 2), None);
        assert_eq!(next_attacker_cursor(None, 0), None);
        assert_eq!(next_attacker_cursor(Some(0), 0), None);
        assert_eq!(ATTACKER_PUSHED, INVALID);
    }

    #[test]
    fn encounter_routines_by_number() {
        assert_eq!(encounter_change(0x115, 1), Some(EncounterChange::Active(1)));
        assert_eq!(encounter_change(0x117, 5), Some(EncounterChange::SpawnsMax(5)));
        assert_eq!(encounter_change(0x119, 2), Some(EncounterChange::SpawnsCurrent(2)));
        assert_eq!(encounter_change(0x128, 3), Some(EncounterChange::Difficulty(3)));
        assert_eq!(encounter_change(0x116, 3), None);
        // encdifficulty.2da: rows 0..5.
        assert_eq!(encounter_difficulty(Some(5), 2, || Some(4.75)), Some(4));
        assert_eq!(encounter_difficulty(Some(5), 2, || Some(-1.5)), Some(-1));
        assert_eq!(encounter_difficulty(Some(5), 5, || Some(4.0)), None);
        assert_eq!(encounter_difficulty(Some(5), -1, || Some(4.0)), None);
        assert_eq!(encounter_difficulty(Some(5), 1, || None), Some(0));
        assert_eq!(encounter_difficulty(None, 99, || panic!("no table")), Some(0));
        assert_eq!(encounter_difficulty(Some(5), 0, || Some(f32::NAN)), Some(i32::MIN));
        assert_eq!(encounter_difficulty(Some(5), 0, || Some(3e9)), Some(i32::MIN));
    }

    /// A world of rand from a seed, a flat floor at `floor`, and lines clear only to points
    /// `clear` accepts.
    struct Flat<F: Fn([f32; 3]) -> bool> {
        seed: u32,
        floor: f32,
        clear: F,
        asked: Vec<[f32; 3]>,
    }

    impl<F: Fn([f32; 3]) -> bool> Destinations for Flat<F> {
        fn rand(&mut self) -> i32 {
            let (next, v) = rand_step(self.seed);
            self.seed = next;
            v
        }
        fn compute_height(&mut self, _: [f32; 3]) -> Option<f32> {
            Some(self.floor)
        }
        fn direct_line_clear(&mut self, _: [f32; 3], to: [f32; 3]) -> Option<bool> {
            self.asked.push(to);
            Some((self.clear)(to))
        }
    }

    #[test]
    fn a_clear_first_point_is_the_answer() {
        let mut w = Flat { seed: 1, floor: 0.5, clear: |_| true, asked: vec![] };
        let (s1, r1) = rand_step(1);
        let (_, r2) = rand_step(s1);
        let at = [10.0, 20.0, 0.0];
        let p = random_destination(&mut w, at, 5).unwrap();
        assert_eq!(p, [(r1 % 10 - 5) as f32 + 10.0, (r2 % 10 - 5) as f32 + 20.0, 0.5]);
        assert_eq!(w.asked.len(), 1);
    }

    #[test]
    fn a_blocked_walk_shortens_turns_and_gives_up_at_the_start() {
        // Nothing is ever clear: the length shrinks by 0.75 per try and turns below 2.5, back to
        // the full length; 22 lines are asked before the position is answered (the counter runs
        // from 0x14 down past 0), unless the length falls below 1 first.
        let mut w = Flat { seed: 7, floor: 0.0, clear: |_| false, asked: vec![] };
        let at = [0.0, 0.0, 0.0];
        assert_eq!(random_destination(&mut w, at, 20), Ok(at));
        assert_eq!(w.asked.len(), 22);
        // rand calls: two for the point, one per turn.
        let mut v = Flat { seed: 7, floor: 0.0, clear: |_| false, asked: vec![] };
        let _ = random_destination(&mut v, at, 20);
        assert!(v.seed != 7);
    }

    #[test]
    fn a_radius_of_zero_is_left_to_the_game() {
        let mut w = Flat { seed: 7, floor: 0.0, clear: |_| true, asked: vec![] };
        assert_eq!(random_destination(&mut w, [0.0; 3], 0), Err(Declined::ZeroSpan));
        // 0x8000_0000 doubled is 0 too.
        assert_eq!(random_destination(&mut w, [0.0; 3], i32::MIN), Err(Declined::ZeroSpan));
        assert_eq!(w.seed, 7);
    }

    /// rand answering a script of values.
    struct Scripted {
        draws: Vec<i32>,
        asked: usize,
    }

    impl Destinations for Scripted {
        fn rand(&mut self) -> i32 {
            self.draws.remove(0)
        }
        fn compute_height(&mut self, _: [f32; 3]) -> Option<f32> {
            Some(0.0)
        }
        fn direct_line_clear(&mut self, _: [f32; 3], _: [f32; 3]) -> Option<bool> {
            self.asked += 1;
            Some(false)
        }
    }

    #[test]
    fn a_short_point_ends_at_the_position() {
        // rand % 2 - 1 = 0 twice: the point is the start, its length 0; blocked, the length
        // (0) is below 2.5, the direction turned (one more rand) and the length back to 0, below
        // 1: the position.
        let mut w = Scripted { draws: vec![1, 3, 2], asked: 0 };
        let at = [4.0, 5.0, 0.0];
        assert_eq!(random_destination(&mut w, at, 1), Ok(at));
        assert_eq!((w.asked, w.draws.len()), (1, 0));
        // A point 1 away (x - 1): blocked, 0.75 is below 2.5, turned (rand 0: reversed), back to 1,
        // still at least 1: the next try; this one is never clear, so every later try turns too.
        let mut w = Scripted { draws: [vec![2, 1], vec![0; 30]].concat(), asked: 0 };
        assert_eq!(random_destination(&mut w, at, 1), Ok(at));
        assert_eq!(w.asked, 22);
    }
}
