//! The arithmetic is the game's: every intermediate the code stores is a float, `_ftol2`
//! truncates (NaN and values outside an int give INT_MIN), the integer sums wrap.

use tsl_combat::range::melee_max_of;
use tsl_combat::roll::{difference, facing_dot, magnitude, normalize};
use tsl_combat::round::animation_stationary;
use tsl_walkmesh::Vec3;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

pub const STACK_LEFTOVERS: [u32; 2] = [0xfeed_0001, 0xfeed_0002];

/// : 0.4, squared and stored: the walls when both lines hit the same object.
pub const SAME_OBJECT_WALLS: f32 = 0.4;
const THIRD: f64 = 3.0;
const TWO: f64 = 2.0;
const HALF_TURN: f64 = 180.0;
const TURN: f64 = 360.0;
const TURN_F: f32 = 360.0;
const RADIANS: f64 = 0.017_453_292_384_743_69;
/// MaxAttackRange: (30.0, a ranged weapon without a range).
const RANGED_DEFAULT: f32 = 30.0;
pub const CLIENT_CONTROLLED: i32 = 1;

/// `_ftol2` with SSE2 (cvttsd2si of the double): truncation; NaN and values outside
/// an int give INT_MIN, as the x87 path does.
pub fn ftol(v: f64) -> i32 {
    if v > -2_147_483_649.0 && v < 2_147_483_648.0 { v.trunc() as i32 } else { i32::MIN }
}

/// The squared length dotProd stores: (x² + y²) + z², a float.
fn length2(v: Vec3) -> f32 {
    let [x, y, z] = v.map(|c| c as f64);
    (x * x + y * y + z * z) as f32
}

/// One of the walls test's ClearLineOfSight(from, to, &hit, &object, OBJECT_INVALID
/// OBJECT_INVALID, 0, 0) calls that answered 0. Its 8th argument (0) only spares the rooms after
/// an object met the line (the room loop runs whenever NoNonWalkPolysDetailed came
/// back clear), so a line is blocked two ways:
/// - a door or placeable met it: the hit point (the CWalkHitInfo's stop, +4) and the last
/// object in the way are written (`object` Some), the rooms not tested
/// - no object did but a room face did: the hit
/// point is written, the object not (`object` None: the local keeps what it held).
///
/// A clear line writes neither.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blocked {
    pub point: Vec3,
    pub object: Option<u32>,
}

/// - the same object both ways, neither OBJECT_INVALID: 0.4² (0.16000001)
/// - different objects: each that isn't OBJECT_INVALID moves its hit point to an object's
/// position - the
/// second one looked up by the FIRST object's id again
/// - then the squared distance between the hit points, back minus there.
pub fn walls(there: Option<Blocked>, back: Option<Blocked>, leftovers: [u32; 2], position: &dyn Fn(u32) -> Option<Vec3>) -> f32 {
    let (mut hit_there, first) = there.map_or(([0.0; 3], leftovers[0]), |b| (b.point, b.object.unwrap_or(leftovers[0])));
    let (mut hit_back, second) = back.map_or(([0.0; 3], leftovers[1]), |b| (b.point, b.object.unwrap_or(leftovers[1])));
    if first == second && first != INVALID && second != INVALID {
        return ((SAME_OBJECT_WALLS as f64) * (SAME_OBJECT_WALLS as f64)) as f32;
    }
    if first != second {
        if first != INVALID
            && let Some(p) = position(first)
        {
            hit_there = p;
        }
        if second != INVALID
            && let Some(p) = position(first)
        {
            hit_back = p;
        }
    }
    let d = difference(hit_back, hit_there);
    length2(d)
}

/// What the walls do to the check: nothing unless above 0 (NaN neither); in an area flagged 1
/// or 2 (CSWSArea +4) the writes and -2 (`writes` true: the area's return_true_4 always
/// answers 1, so the test never stops there); elsewhere -5 per whole metre (sqrt, stored as a
/// float, truncated).
pub fn walls_modifier(walls: f32, area_flags: u32) -> (i32, bool) {
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(walls > 0.0) {
        return (0, false);
    }
    if area_flags & 3 != 0 {
        return (-2, true);
    }
    let metres = ((walls as f64).sqrt() as f32) as f64;
    (ftol(metres).wrapping_mul(-5), false)
}

/// What a check reads of the perceiver (the creature whose test it is).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Perceiver {
    pub position: Vec3,
    pub orientation: Vec3,
    pub rolls: [u8; 4],
    /// GetSkillRank(3 (Awareness), the target's AsSWSObject, 0) of its stats (`movsx`: a char).
    pub awareness: i8,
    pub detect_mode: u8,
    pub running: bool,
    pub in_combat: bool,
    /// low word (AnimationStationary's argument).
    pub animation: u16,
    /// Its stats' BlindSpot.
    pub blind_spot: f32,
    /// CServerExoApp::GetClientObjectByObjectId(its id) isn't null.
    pub client: bool,
}

/// What a check reads of the target (the creature that may be sneaking).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub position: Vec3,
    pub rolls: [u8; 4],
    /// GetSkillRank(2 (Stealth), the perceiver's AsSWSObject, 0) of its stats (a char).
    pub stealth_rank: i8,
    pub stealth_mode: u8,
    pub animation: u16,
    /// : CreatureSize (1..5; LoadCreature reads it, default 3).
    pub creature_size: i32,
    pub client: bool,
}

impl Target {
    /// The check runs only for ranks in Stealth and a stealth mode.
    pub fn sneaking(&self) -> bool {
        self.stealth_rank != 0 && self.stealth_mode != 0
    }
}

/// Awareness: whole in detect mode (1 or 2), else halved toward 0 (`cdq; sub; sar 1`).
fn awareness_term(p: &Perceiver) -> i32 {
    let rank = p.awareness as i32;
    if matches!(p.detect_mode, 1 | 2) { rank } else { rank / 2 }
}

/// The target's size: 1 -8, 2 -4, 4 +4, 5 +8.
pub fn size_modifier(size: i32) -> i32 {
    match size {
        1 => -8,
        2 => -4,
        4 => 4,
        5 => 8,
        _ => 0,
    }
}

/// on the perceiver's stats with the target: its loop over the class count does
/// nothing and it answers 0.
pub fn class_bonus() -> i32 {
    0
}

pub fn listen_check(walls: i32, area_listen: i32, p: &Perceiver, t: &Target) -> bool {
    if !t.sneaking() {
        return true;
    }
    let mut m = walls;
    if t.stealth_mode == 1 {
        m = m.wrapping_sub(t.stealth_rank as i32).wrapping_sub(t.rolls[1] as i32);
    }
    m = m.wrapping_add(awareness_term(p));
    m = (p.rolls[3] as i32).wrapping_add(m).wrapping_add(area_listen);
    if p.running {
        m = m.wrapping_sub(5);
    }
    if p.in_combat {
        m = m.wrapping_sub(10);
    }
    if animation_stationary(t.animation) {
        m = m.wrapping_sub(5);
    }
    if animation_stationary(p.animation) {
        m = m.wrapping_add(5);
    }
    let distance = magnitude(difference(p.position, t.position));
    m = m.wrapping_sub(ftol(distance as f64 / THIRD));
    m = m.wrapping_add(size_modifier(t.creature_size));
    m = class_bonus().wrapping_add(m);
    m > 0
}

/// Whether the target stands in the perceiver's blind spot: the angle (acos, stored as a
/// float) between the perceiver's normalized orientation and the normalized direction to the
/// target (its orientation where the two stand on one spot) lies in [180 - BlindSpot/2,
/// BlindSpot/2 + 180] degrees, clamped to [0, 360], each bound stored as a float in degrees and
/// then in radians.
pub fn in_blind_spot(p: &Perceiver, target: Vec3) -> bool {
    let to = difference(target, p.position);
    let [x, y, z] = to.map(|c| c as f64);
    let d2 = (z * z + (y * y + x * x)) as f32;
    let dir = if (d2 as f64) > 0.0 { normalize(to) } else { p.orientation };
    let facing = normalize(p.orientation);
    let cos = facing_dot(dir, facing);
    let angle = (cos as f64).acos() as f32;
    let half = p.blind_spot as f64 / TWO;
    let mut low = (HALF_TURN - half) as f32;
    let mut high = (half + HALF_TURN) as f32;
    if (low as f64) < 0.0 {
        low = 0.0;
    }
    if (high as f64) > TURN {
        high = TURN_F;
    }
    let low = (low as f64 * RADIANS) as f32;
    let high = (high as f64 * RADIANS) as f32;
    // `fcompp; test ah, 0x41; jp` then `test ah, 1; jne`: low <= angle, and not high < angle.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    let inside = low <= angle && !(high < angle);
    inside
}

/// The integers DoSpotDetection puts in the CSWCCMessageData it broadcasts (SetInteger 0..=10
/// objects 0 the perceiver, 1 the target): 1, the perceiver's roll, the target's
/// the awareness term, the stealth rank (stealth mode 1, else 0), 5 for the
/// perceiver standing, 5 for the target standing, the distance term (negated), -10 for the blind
/// spot, -5 running, -10 in combat.
pub type Message = [i32; 11];

/// DoSpotDetection's check against a sneaking target, and what it broadcasts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub seen: bool,
    /// The message, when seen (the game makes it then and frees it after any broadcast).
    pub message: Option<Message>,
}

/// DoSpotDetection's check against a sneaking target (seen when the modifier is at least 1):
/// less its stealth rank and roll in stealth mode 1, plus awareness and the
/// perceiver's roll, -5 running, -10 when the target stands in the blind spot (only
/// a perceiver without a client object looking at a target with one), -10 in combat, -5 for the
/// target standing, +5 for the perceiver standing, plus the thirds of a metre past 2 (the
/// distance's thirds stored as a float; above 2, `_ftol2` of the rest). A target not sneaking is
/// seen, with no message.
pub fn spot_check(p: &Perceiver, t: &Target) -> Spot {
    if !t.sneaking() {
        return Spot { seen: true, message: None };
    }
    let mut m: i32 = 0;
    let mut rank_term = 0;
    if t.stealth_mode == 1 {
        rank_term = t.stealth_rank as i32;
        m = m.wrapping_sub(rank_term).wrapping_sub(t.rolls[0] as i32);
    }
    let aware = awareness_term(p);
    m = m.wrapping_add(aware);
    m = (p.rolls[2] as i32).wrapping_add(m);
    let mut running_term = 0;
    if p.running {
        m = m.wrapping_sub(5);
        running_term = -5;
    }
    let mut blind_term = 0;
    if !p.client && t.client && in_blind_spot(p, t.position) {
        m = m.wrapping_sub(10);
        blind_term = -10;
    }
    let mut combat_term = 0;
    if p.in_combat {
        m = m.wrapping_sub(10);
        combat_term = -10;
    }
    let mut target_standing = 0;
    if animation_stationary(t.animation) {
        m = m.wrapping_sub(5);
        target_standing = 5;
    }
    let mut perceiver_standing = 0;
    if animation_stationary(p.animation) {
        m = m.wrapping_add(5);
        perceiver_standing = 5;
    }
    let thirds = (magnitude(difference(p.position, t.position)) as f64 / THIRD) as f32;
    let mut distance_term = 0;
    if (thirds as f64) > TWO {
        let n = ftol(thirds as f64 - TWO);
        distance_term = n.wrapping_neg();
        m = m.wrapping_sub(distance_term);
    }
    let seen = m > 0;
    let message = seen.then_some([1, p.rolls[2] as i32, t.rolls[0] as i32, aware, rank_term, perceiver_standing, target_standing, distance_term, blind_term, running_term, combat_term]);
    Spot { seen, message }
}

/// To whom the spot check's message goes: BroadcastStealthDetectionData on the perceiver when
/// it has a client object, else on the target when it has one, else nobody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BroadcastBy {
    Perceiver,
    Target,
}

pub fn broadcast_by(p: &Perceiver, t: &Target) -> Option<BroadcastBy> {
    if p.client {
        Some(BroadcastBy::Perceiver)
    } else if t.client {
        Some(BroadcastBy::Target)
    } else {
        None
    }
}

/// The right hand's weapon as MaxAttackRange reads it (inventory slot 0x10): its base item's
/// Ranged byte and maximum range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weapon {
    pub ranged: u8,
    pub max_range: f32,
}

/// CSWSCreature::MaxAttackRange(target, 0, 0): a ranged weapon's maximum range (30
/// when 0) plus the creature's Awareness ranks when above 0 (GetSkillRank(3, null, 0); the int
/// widened and added, stored as a float); without one, DesiredAttackRange(target, 0) plus 0.5
/// (`desired`: None where it isn't known). The second argument's GetUseRange branch and the
/// third's 20 aren't DoListenDetection's.
pub fn max_attack_range(weapon: Option<Weapon>, awareness: i8, desired: impl FnOnce() -> Option<f32>) -> Option<f32> {
    match weapon {
        Some(w) if w.ranged > 0 => {
            let mut range = w.max_range;
            if range == 0.0 {
                range = RANGED_DEFAULT;
            }
            if awareness > 0 {
                range = (awareness as f64 + range as f64) as f32;
            }
            Some(range)
        }
        _ => desired().map(melee_max_of),
    }
}

/// MaxAttackRange(target, use_range, short) whole, as far as it's standalone: a ranged weapon's 20
/// with the third argument, else `max_attack_range`'s; without a ranged weapon the
/// second argument's GetUseRange(target) + 0.1 isn't standalone (None), else DesiredAttackRange(target
/// 0) + 0.5 (`desired` answers DesiredAttackRange: 0 for no object, None where it isn't known).
/// `awareness` is asked only for a ranged weapon without the third argument, as the engine asks
/// GetSkillRank.
pub fn max_attack_range_with(weapon: Option<Weapon>, use_range: bool, short: bool, awareness: impl FnOnce() -> Option<i8>, desired: impl FnOnce() -> Option<f32>) -> Option<f32> {
    match weapon {
        Some(w) if w.ranged > 0 => {
            if short {
                return Some(RANGED_SHORT);
            }
            max_attack_range(weapon, awareness()?, desired)
        }
        _ if use_range => None,
        _ => desired().map(melee_max_of),
    }
}

/// : MaxAttackRange's ranged answer with its third argument.
const RANGED_SHORT: f32 = 20.0;

/// DesiredAttackRange(target, 0) for a creature target: 1.6 plus the
/// perceiver's appearance.2da HITRADIUS, plus the target's, each sum stored as a float.
/// GetFLOATEntry writes its output on every path (a missing row or empty cell the
/// table's default or 0), so every lookup adds the value it wrote, never what the float held
/// before. `None` is only a table the caller can't read: it adds 0.
pub fn desired_range(own: Option<f32>, theirs: Option<f32>) -> f32 {
    let first = own.unwrap_or(0.0);
    let second = theirs.unwrap_or(0.0);
    let sum = (tsl_combat::range::DESIRED_BASE as f64 + first as f64) as f32;
    (sum as f64 + second as f64) as f32
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn ftol_truncates_and_gives_int_min_outside() {
        assert_eq!((ftol(2.9), ftol(-2.9), ftol(0.4), ftol(-0.0)), (2, -2, 0, 0));
        assert_eq!((ftol(f64::NAN), ftol(3e9), ftol(-3e9)), (i32::MIN, i32::MIN, i32::MIN));
        assert_eq!((ftol(2_147_483_647.9), ftol(-2_147_483_648.9)), (i32::MAX, i32::MIN));
    }

    #[test]
    fn walls_follow_the_hit_objects() {
        let none = |_: u32| None;
        // Both lines clear, the locals OBJECT_INVALID: the hit points stay 0, nothing.
        assert_eq!(walls(None, None, [INVALID; 2], &none), 0.0);
        // The same object both ways (or both leftovers equal and valid): 0.4f * 0.4f stored.
        let door = Blocked { point: [1.0, 2.0, 3.0], object: Some(0x45) };
        let back = Blocked { point: [5.0, 2.0, 3.0], object: Some(0x45) };
        assert_eq!(walls(Some(door), Some(back), [0; 2], &none).to_bits(), 0x3e23_d70b);
        assert_eq!(walls(None, None, [0x12, 0x12], &none).to_bits(), 0x3e23_d70b);
        // Different objects, neither found: the hit points' squared distance, back minus there.
        let other = Blocked { point: [5.0, 2.0, 3.0], object: Some(0x46) };
        assert_eq!(walls(Some(door), Some(other), [0; 2], &none), 16.0);
        // Found: both points become the FIRST object's position (looked up twice): 0.
        let found = |id: u32| (id == 0x45).then_some([9.0f32, 9.0, 9.0]);
        assert_eq!(walls(Some(door), Some(other), [0; 2], &found), 0.0);
        // Only the second found: neither moves (the second lookup asks for the first's id).
        let second_only = |id: u32| (id == 0x46).then_some([9.0f32, 9.0, 9.0]);
        assert_eq!(walls(Some(door), Some(other), [0; 2], &second_only), 16.0);
        // A clear line back, its leftover OBJECT_INVALID: the first object found moves the
        // first point only; the second stays at 0.
        assert_eq!(walls(Some(door), None, [0, INVALID], &found), 243.0);
        // As DoStealthDetection leaves the locals: a clear line back keeps the leftover, which
        // differs from the door's id and isn't OBJECT_INVALID, so the door's position is looked
        // up for both points: 0.
        assert_eq!(walls(Some(door), None, STACK_LEFTOVERS, &found), 0.0);
        assert_eq!(walls(None, None, STACK_LEFTOVERS, &found), 0.0);
        // A room face met a line no object met: its point is written, its object local keeps
        // the leftover. One way only: the squared distance from the origin (the other point
        // stays 0), the leftovers no object's id.
        let wall = Blocked { point: [7.0, 3.0, 1.5], object: None };
        assert_eq!(walls(Some(wall), None, STACK_LEFTOVERS, &found), 60.25);
        assert_eq!(walls(None, Some(wall), STACK_LEFTOVERS, &found), 60.25);
        // Both ways: the points' squared distance.
        let wall_back = Blocked { point: [7.0, 3.0, 3.5], object: None };
        assert_eq!(walls(Some(wall), Some(wall_back), STACK_LEFTOVERS, &found), 4.0);
        // A door there and a room face back: the back local keeps its leftover, which isn't
        // OBJECT_INVALID, so the back point moves to the door's position too (the second
        // lookup asks for the first's id): 0. Read as if the door's id were written back, it
        // would be the same object both ways: 0.16.
        assert_eq!(walls(Some(door), Some(wall), STACK_LEFTOVERS, &found), 0.0);
        assert_eq!(walls(Some(door), Some(Blocked { object: Some(0x45), ..wall }), STACK_LEFTOVERS, &found).to_bits(), 0x3e23_d70b);
        // A leftover OBJECT_INVALID back: the back point stays the room face's.
        assert_eq!(walls(Some(door), Some(wall), [0, INVALID], &found), 4.0 + 36.0 + 56.25);
    }

    #[test]
    fn the_walls_modifier() {
        assert_eq!(walls_modifier(0.0, 0), (0, false));
        assert_eq!(walls_modifier(f32::NAN, 0), (0, false));
        assert_eq!(walls_modifier(-1.0, 0), (0, false));
        // 0.16: sqrt 0.4, truncated to 0 metres.
        assert_eq!(walls_modifier(0.16, 0), (0, false));
        assert_eq!(walls_modifier(16.0, 0), (-20, false));
        assert_eq!(walls_modifier(24.9, 0), (-20, false));
        assert_eq!(walls_modifier(0.16, 2), (-2, true));
        assert_eq!(walls_modifier(16.0, 1), (-2, true));
        assert_eq!(walls_modifier(16.0, 4), (-20, false));
    }

    fn perceiver() -> Perceiver {
        Perceiver { position: [0.0; 3], orientation: [1.0, 0.0, 0.0], rolls: [0, 0, 7, 9], awareness: 5, detect_mode: 0, running: false, in_combat: false, animation: 10000, blind_spot: 120.0, client: false }
    }

    fn sneaker() -> Target {
        Target { position: [6.5, 0.0, 0.0], rolls: [14, 17, 0, 0], stealth_rank: 8, stealth_mode: 1, animation: 0x2712, creature_size: 3, client: true }
    }

    #[test]
    fn listen_check_terms() {
        let (p, t) = (perceiver(), sneaker());
        // walls 0 - rank 8 - roll 17 + awareness 5/2 = 2 + roll 9 + area 0 + standing 5 -
        // 6.5/3 = 2 + size 0 = -11: not heard.
        assert!(!listen_check(0, 0, &p, &t));
        // The area's ModListenCheck +12 gives 1.
        assert!(listen_check(0, 12, &p, &t));
        assert!(!listen_check(0, 11, &p, &t));
        // Detect mode: awareness whole (+3 more).
        assert!(listen_check(0, 9, &Perceiver { detect_mode: 1, ..p }, &t));
        assert!(!listen_check(0, 8, &Perceiver { detect_mode: 1, ..p }, &t));
        // Stealth mode 2: rank and roll not subtracted (+25).
        assert!(listen_check(0, 0, &p, &Target { stealth_mode: 2, ..t }));
        // Negative awareness halves toward 0: -5 / 2 = -2.
        assert!(listen_check(0, 16, &Perceiver { awareness: -5, ..p }, &t));
        assert!(!listen_check(0, 15, &Perceiver { awareness: -5, ..p }, &t));
        // Size 5: +8; size 1: -8.
        assert!(listen_check(0, 4, &p, &Target { creature_size: 5, ..t }));
        assert!(!listen_check(0, 19, &p, &Target { creature_size: 1, ..t }));
        // The target standing still: -5; running -5; combat -10.
        assert!(!listen_check(0, 16, &p, &Target { animation: 10000, ..t }));
        assert!(listen_check(0, 17, &p, &Target { animation: 10000, ..t }));
        assert!(listen_check(0, 17, &Perceiver { running: true, ..p }, &t));
        assert!(listen_check(0, 22, &Perceiver { in_combat: true, ..p }, &t));
        assert!(!listen_check(0, 21, &Perceiver { in_combat: true, ..p }, &t));
        // No rank, or no stealth mode: heard whatever the sum.
        assert!(listen_check(-100, 0, &p, &Target { stealth_rank: 0, ..t }));
        assert!(listen_check(-100, 0, &p, &Target { stealth_mode: 0, ..t }));
        // The distance: 9 m is 3 thirds (12 + 2 - 3 + ... = 0 at area 12 + 1).
        assert!(!listen_check(0, 12, &p, &Target { position: [9.0, 0.0, 0.0], ..t }));
        assert!(listen_check(0, 13, &p, &Target { position: [9.0, 0.0, 0.0], ..t }));
    }

    #[test]
    fn spot_check_terms_and_message() {
        let (p, t) = (perceiver(), Target { client: false, ..sneaker() });
        // 0 - 8 - 14 + 2 + 7 + standing 5 (the target walks): -8, 6.5 m is 2.1667 thirds:
        // ftol(0.1667) = 0. Not seen, no message.
        assert_eq!(spot_check(&p, &t), Spot { seen: false, message: None });
        // Stealth mode 2 drops rank and roll: 14 + 0 = 14.
        let s = spot_check(&p, &Target { stealth_mode: 2, ..t });
        assert_eq!(s, Spot { seen: true, message: Some([1, 7, 14, 2, 0, 5, 0, 0, 0, 0, 0]) });
        // Far: 30 m is 10 thirds, ftol(8.0) = 8, the term -8, the modifier +8: -8 + 8 = 0, not
        // seen; a roll of 8 more than 7 makes it 1.
        let far = Target { position: [30.0, 0.0, 0.0], ..t };
        assert_eq!(spot_check(&p, &far), Spot { seen: false, message: None });
        let sharper = Perceiver { rolls: [0, 0, 8, 9], ..p };
        assert_eq!(spot_check(&sharper, &far), Spot { seen: true, message: Some([1, 8, 14, 2, 8, 5, 0, -8, 0, 0, 0]) });
        // Everything that subtracts: running, combat, the target standing, the blind spot.
        let all = Perceiver { running: true, in_combat: true, detect_mode: 2, rolls: [0, 0, 40, 0], ..p };
        let behind = Target { position: [-30.0, 0.0, 0.0], animation: 10000, client: true, ..t };
        // 0 - 8 - 14 + 5 + 40 - 5 - 10 - 10 - 5 + 5 + 8 = 6.
        assert_eq!(spot_check(&all, &behind), Spot { seen: true, message: Some([1, 40, 14, 5, 8, 5, 5, -8, -10, -5, -10]) });
    }

    #[test]
    fn the_blind_spot_arc() {
        let p = perceiver();
        // Facing +x with a 120 degree blind spot: behind is [120, 240] degrees, acos tops at 180.
        assert!(in_blind_spot(&p, [-5.0, 0.0, 0.0]));
        assert!(!in_blind_spot(&p, [5.0, 0.0, 0.0]));
        assert!(!in_blind_spot(&p, [0.0, 5.0, 0.0]), "90 degrees");
        // 130 degrees off: in; 110: out.
        let at = |deg: f32| [5.0 * deg.to_radians().cos(), 5.0 * deg.to_radians().sin(), 0.0];
        assert!(in_blind_spot(&p, at(130.0)));
        assert!(!in_blind_spot(&p, at(110.0)));
        // A blind spot of 0: only straight behind (180 degrees, both bounds pi).
        assert!(!in_blind_spot(&Perceiver { blind_spot: 0.0, ..p }, at(170.0)));
        // 400 degrees: the bounds clamp to [0, 360], everything is in.
        assert!(in_blind_spot(&Perceiver { blind_spot: 400.0, ..p }, [5.0, 0.0, 0.0]));
        // On the same spot the direction is the orientation itself: 0 degrees, not in.
        assert!(!in_blind_spot(&p, [0.0, 0.0, 0.0]));
    }

    #[test]
    fn max_attack_range_by_weapon() {
        let none = || -> Option<f32> { None };
        // A ranged weapon: its range, plus awareness above 0.
        let blaster = Weapon { ranged: 1, max_range: 25.0 };
        assert_eq!(max_attack_range(Some(blaster), 4, none), Some(29.0));
        assert_eq!(max_attack_range(Some(blaster), 0, none), Some(25.0));
        assert_eq!(max_attack_range(Some(blaster), -3, none), Some(25.0));
        assert_eq!(max_attack_range(Some(Weapon { ranged: 1, max_range: 0.0 }), 0, none), Some(30.0));
        // A melee weapon or none: the desired range plus 0.5, stored.
        let melee = Some(Weapon { ranged: 0, max_range: 0.0 });
        let desired = desired_range(Some(0.25), Some(0.5));
        assert_eq!(desired, (1.6f32 + 0.25) + 0.5);
        assert_eq!(max_attack_range(melee, 9, || Some(desired)), Some((desired as f64 + 0.5) as f32));
        assert_eq!(max_attack_range(None, 9, none), None);
        // A lookup that finds nothing adds what GetFLOATEntry wrote (the default or 0), not
        // the first radius again; an unreadable table adds 0.
        assert_eq!(desired_range(Some(0.25), None), (1.6f32 + 0.25) + 0.0);
        assert_eq!(desired_range(None, Some(0.25)), (1.6f32 + 0.0) + 0.25);
        assert_eq!(desired_range(None, None), 1.6);
        // The other arguments: a ranged weapon's 20 with the third; without one, the second's
        // GetUseRange isn't standalone; awareness asked only where the engine asks it.
        let never = || -> Option<i8> { panic!("awareness asked") };
        assert_eq!(max_attack_range_with(Some(blaster), false, true, never, none), Some(20.0));
        assert_eq!(max_attack_range_with(Some(blaster), true, false, || Some(2), none), Some(27.0));
        assert_eq!(max_attack_range_with(melee, true, false, never, || Some(1.0)), None);
        assert_eq!(max_attack_range_with(None, false, true, never, || Some(0.0)), Some(0.5));
    }
}
