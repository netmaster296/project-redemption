//! - the creature's index in its area's x-sorted object list (GetArea's result is not
//! tested), `around` emptied (`front` is not); not in the list: nothing more
//! - the facing `n` = normalize, the point 4 m behind = the position plus
//! `n` x -4 (each product stored, then `operator*`'s float sums), the base angle = Yaw(n)
//! - from the creature's index outward, one step each way per turn (the lower side first), until
//! both ends are passed: each other id's object that [`candidate`] takes, at the
//! squared distance `(dx dx + dy dy) + dz dz` (stored) strictly under its range squared (the
//! hostile range when the test says hostile, both squares stored as floats):
//! - its angle Yaw(d) - base (stored), brought into 0..359 by whole turns of 360 (`< 0`: + 360
//! `> 359.0`: - 360), goes into `around` before the first entry whose angle is larger (an
//! equal one after the earlier; the distances ride along in a list of their own, unused)
//! - when `d. o >= 0` and normalize(object - the point behind)
//! (Vector::Normalize) `. o > 0.866`, it goes into `front` before the first entry farther away.
//!
//! : 0 for none; else hostile = 0 and by the type byte (+8):
//! - 9, a placeable: usable; hostile when is set and its
//! reputation toward the creature is at most 10
//! - anything else: 0.

use crate::interact::normalize;
use tsl_walkmesh::Vec3;
use crate::jump::yaw;

pub mod kind {
    pub const CREATURE: u8 = 5;
    pub const TRIGGER: u8 = 7;
    pub const PLACEABLE: u8 = 9;
    pub const DOOR: u8 = 10;
}

pub const BEHIND: f32 = -4.0;
pub const CONE: f64 = 0.866;

/// What the two functions read and ask.
pub trait PassiveWorld {
    fn id(&mut self) -> u32;
    fn position(&mut self) -> Vec3;
    fn orientation(&mut self) -> Vec3;
    fn faction(&mut self) -> u32;
    fn area_count(&mut self) -> i32;
    fn area_id_at(&mut self, index: i32) -> u32;
    /// : the game object's type byte (+8), None for no object.
    fn object_type(&mut self, id: u32) -> Option<u8>;
    fn object_position(&mut self, id: u32) -> Vec3;
    fn creature_dead(&mut self, id: u32) -> bool;
    fn creature_party(&mut self, id: u32) -> u32;
    fn creature_hit_points(&mut self, id: u32) -> i16;
    /// CSWSCreature::GetVisibleListElement(id) on the observer: the entry's byte +4
    /// None for no entry.
    fn visible_flags(&mut self, id: u32) -> Option<u8>;
    fn spot(&mut self, id: u32) -> bool;
    /// CSWSObject::GetAIStateReputation(id) on the observer: the byte.
    fn ai_state_reputation(&mut self, id: u32) -> u8;
    /// The trigger cast: its and; None when the cast is null.
    fn trigger(&mut self, id: u32) -> Option<(u32, u32)>;
    /// CExoArrayList::Count(observer id) of the trigger's.
    fn trigger_detected(&mut self, id: u32, observer: u32) -> i32;
    fn placeable(&mut self, id: u32) -> Option<(u32, u32)>;
    fn door(&mut self, id: u32) -> Option<(u8, u32)>;
    /// CSWSObject::GetReputation(observer, 0) on the object (a trigger or placeable).
    fn reputation(&mut self, id: u32, toward: u32) -> i32;
}

/// (see the module's comment): (taken, hostile). `ty` is the
/// object's type byte, None for a null object (nothing answered, the flag left as it was: false
/// here).
pub fn candidate<W: PassiveWorld + ?Sized>(w: &mut W, id: u32, ty: Option<u8>) -> (bool, bool) {
    let Some(ty) = ty else { return (false, false) };
    match ty {
        kind::CREATURE => {
            if w.creature_dead(id) {
                return (false, false);
            }
            let dying = w.creature_party(id) != 0 && w.creature_hit_points(id) <= 0;
            if dying {
                return (false, false);
            }
            let seen = match w.visible_flags(id) {
                Some(flags) if flags & 1 != 0 => true,
                _ => w.spot(id),
            };
            let hostile = seen && w.ai_state_reputation(id) == 2;
            (seen, hostile)
        }
        kind::TRIGGER => {
            let Some((trap, faction)) = w.trigger(id) else { return (false, false) };
            if trap == 0 {
                return (false, false);
            }
            let me = w.id();
            let taken = w.trigger_detected(id, me) != 0 || w.reputation(id, me) > 0x59 || faction == w.faction();
            (taken, false)
        }
        kind::PLACEABLE => {
            let Some((usable, can_be_hostile)) = w.placeable(id) else { return (false, false) };
            if usable == 0 {
                return (false, false);
            }
            let hostile = can_be_hostile != 0 && {
                let me = w.id();
                w.reputation(id, me) <= 10
            };
            (true, hostile)
        }
        kind::DOOR => match w.door(id) {
            Some((closed_flag, other)) => (closed_flag == 0 && other == 0, false),
            None => (false, false),
        },
        _ => (false, false),
    }
}

/// The index before the first entry larger than `value` (`fcompp; test ah, 0x41; jne`: an equal
/// or unordered entry is passed).
fn sorted_at(list: &[f32], value: f32) -> usize {
    list.iter().position(|&e| e > value).unwrap_or(list.len())
}

/// A float list's insert at `k`, or its Add at the end.
fn put(list: &mut Vec<f32>, k: usize, value: f32) {
    if k < list.len() { list.insert(k, value) } else { list.push(value) }
}

/// The id list's insert at `k` when `k` was inside the float list (`len` its length before), else
/// an Add at the end.
fn put_id(list: &mut Vec<u32>, k: usize, len: usize, id: u32) {
    if k < len { list.insert(k, id) } else { list.push(id) }
}

/// An angle brought into the game's range: `fcomp 0.0; test ah, 5; jp` (under 0: + 360, as a
/// double, stored) then `fcomp 359.0; test ah, 0x41; jne` (over 359: - 360).
pub fn wrap_angle(mut a: f32) -> f32 {
    while a < 0.0 {
        a = (a as f64 + 360.0) as f32;
    }
    while a > 359.0 {
        a = (a as f64 - 360.0) as f32;
    }
    a
}

/// (see the module's comment).
pub fn passive_lists<W: PassiveWorld + ?Sized>(w: &mut W, hostile_range: f32, other_range: f32, front: &mut Vec<u32>, around: &mut Vec<u32>) {
    passive_lists_traced(w, hostile_range, other_range, front, around);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Traced {
    pub angles: Vec<f32>,
    pub distances: Vec<f32>,
    pub front_distances: Vec<f32>,
}

#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn passive_lists_traced<W: PassiveWorld + ?Sized>(w: &mut W, hostile_range: f32, other_range: f32, front: &mut Vec<u32>, around: &mut Vec<u32>) -> Option<Traced> {
    let me = w.id();
    let count = w.area_count();
    let mut index = 0;
    while index < count && w.area_id_at(index) != me {
        index += 1;
    }
    around.clear();
    if index >= w.area_count() {
        return None;
    }
    let (mut angles, mut distances, mut front_distances): (Vec<f32>, Vec<f32>, Vec<f32>) = (Vec::new(), Vec::new(), Vec::new());
    let at = w.position();
    let o = w.orientation();
    let n = normalize(o);
    let behind_offset = n.map(|c| (BEHIND as f64 * c as f64) as f32);
    let behind = [0, 1, 2].map(|i| (behind_offset[i] as f64 + at[i] as f64) as f32);
    let base = yaw(n);
    let (mut lower, mut upper) = (true, true);
    let mut step = 1;
    while lower || upper {
        for side in [false, true] {
            if (!side && !lower) || (side && !upper) {
                continue;
            }
            let i = if side { index + step } else { index - step };
            if !side && i < 0 {
                lower = false;
                continue;
            }
            if side && i >= w.area_count() {
                upper = false;
                continue;
            }
            let id = w.area_id_at(i);
            if id == me {
                continue;
            }
            let ty = w.object_type(id);
            let (taken, hostile) = candidate(w, id, ty);
            if !taken {
                continue;
            }
            let p = w.object_position(id);
            let d = [p[0] - at[0], p[1] - at[1], p[2] - at[2]];
            let squared = ((d[0] as f64 * d[0] as f64 + d[1] as f64 * d[1] as f64) + d[2] as f64 * d[2] as f64) as f32;
            let range = if hostile { hostile_range } else { other_range };
            let limit = (range as f64 * range as f64) as f32;
            // `fcompp; test ah, 0x41; jne`: the limit at or below it (or NaN) skips.
            if !(limit > squared) {
                continue;
            }
            let angle = wrap_angle((yaw(d) as f64 - base as f64) as f32);
            // / CExoArrayList::Insert at the index found, else /
            // (an Add at the end).
            let k = sorted_at(&angles, angle);
            put(&mut angles, k, angle);
            put(&mut distances, k, squared);
            put_id(around, k, angles.len() - 1, id);
            let ahead = ((d[0] as f64 * o[0] as f64 + d[1] as f64 * o[1] as f64) + d[2] as f64 * o[2] as f64) as f32;
            // `fcomp 0.0; test ah, 1; jne`: below 0 (or NaN) skips.
            if !(ahead >= 0.0) {
                continue;
            }
            let p = w.object_position(id);
            let e = normalize([p[0] - behind[0], p[1] - behind[1], p[2] - behind[2]]);
            let cone = ((e[0] as f64 * o[0] as f64 + e[1] as f64 * o[1] as f64) + e[2] as f64 * o[2] as f64) as f32;
            // `fcomp 0.866; test ah, 0x41; jne`: at or below it (or NaN) skips.
            if !(cone as f64 > CONE) {
                continue;
            }
            let k = sorted_at(&front_distances, squared);
            put(&mut front_distances, k, squared);
            // `front` isn't emptied first: an index inside the distances is an Insert there, the
            // end of the distances an Add at the end of `front`.
            put_id(front, k, front_distances.len() - 1, id);
        }
        step += 1;
    }
    Some(Traced { angles, distances, front_distances })
}

#[cfg(test)]
#[path = "passive_tests.rs"]
mod tests;
