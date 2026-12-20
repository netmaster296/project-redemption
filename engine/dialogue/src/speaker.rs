//! Who speaks: CSWSDialog::GetSpeaker and (an object leaves the
//! conversation), over the steps' `Host` (the step's object is the conversation's owner).

use crate::flow::{At, Call, Class, Field, Host};
use crate::model::INVALID_OBJECT;

pub fn exo_eq(a: Option<&[u8]>, b: &[u8]) -> bool {
    a.unwrap_or(&[]) == b
}

/// GetSpeaker: the object `tag` names for the conversation, 0 for none. A tag is
/// looked up once (the cache, CSWSDialog : a cached object gone empties it and the tag is
/// looked up again): the owner's own tag is the owner, else the nearest object with it within
/// 1000 m (GetNearestObjectByName). The object is refused when it is in another area or more
/// than 1000 m away
/// or while another conversation's owner still holds it; else it is pulled into this one
/// (SetDialogOwner; a creature's actions are looked at, ActionManager(2), and it starts
/// talking, SetActivity(4, 1, 0)).
pub fn get_speaker(h: &mut dyn Host, tag: &[u8]) -> u32 {
    let owner = h.object_id();
    let cache = h.speakers();
    let mut count = cache.len();
    let mut i = 0usize;
    let mut found = INVALID_OBJECT;
    while i < count {
        if exo_eq(Some(&cache[i].1), tag) {
            found = cache[i].0;
            if h.object_class(found) == Class::Missing {
                h.clear_speakers();
                count = 0;
                i = 0;
            }
            break;
        }
        i += 1;
    }
    if i == count {
        let owner_tag = h.object_tag();
        found = if exo_eq(owner_tag.as_deref(), tag) { owner } else { h.nearest_by_name(owner, tag, 1000.0) };
        h.push_speaker(found, tag.to_vec());
    }
    if found == INVALID_OBJECT || h.object_class(found) == Class::Missing {
        return 0;
    }
    let (Some(at), Some(owner_at)) = (h.position(found), h.position(owner)) else { return 0 };
    // Vector::operator-= (f32 each), the squares summed on the x87 and stored as a float.
    let d = [at[0] - owner_at[0], at[1] - owner_at[1], at[2] - owner_at[2]];
    let d2 = ((d[0] as f64 * d[0] as f64 + d[1] as f64 * d[1] as f64) + d[2] as f64 * d[2] as f64) as f32;
    let same_area = h.area_of(found) == h.area_of(owner);
    // fcompp with 1000 * 1000 (a float): out of range when strictly above; NaN is in range.
    let far = !same_area || (d2 > 1_000_000.0 && !h.ignores_range(found));
    let dialog_owner = h.get(Field::Owner);
    if far {
        if h.conversation_of(found) == dialog_owner {
            h.call(Call::Leave { id: found }, At::None);
        }
        return 0;
    }
    let theirs = h.conversation_of(found);
    if theirs != INVALID_OBJECT && theirs != dialog_owner {
        if h.object_class(theirs) != Class::Missing && h.conversation_of(theirs) == h.conversation_of(found) {
            return 0;
        }
        h.call(Call::SetDialogOwner { obj: found, id: INVALID_OBJECT }, At::None);
    }
    if h.conversation_of(found) != INVALID_OBJECT {
        return found;
    }
    h.call(Call::SetDialogOwner { obj: found, id: dialog_owner }, At::None);
    if h.object_class(found) != Class::Creature {
        return found;
    }
    h.call(Call::ActionManager { obj: found, arg: 2 }, At::None);
    h.call(Call::SetActivity { obj: found, activity: 4, a: 1, b: 0 }, At::None);
    found
}

/// : `id` leaves the conversation if it belongs to it (its is the dialogue's
/// owner): SetDialogOwner(invalid), and a creature stops talking (SetActivity(4, 0, 0)).
pub fn leave(h: &mut dyn Host, id: u32) {
    if h.object_class(id) == Class::Missing {
        return;
    }
    if h.conversation_of(id) != h.get(Field::Owner) {
        return;
    }
    h.call(Call::SetDialogOwner { obj: id, id: INVALID_OBJECT }, At::None);
    if h.object_class(id) == Class::Creature {
        h.call(Call::SetActivity { obj: id, activity: 4, a: 0, b: 0 }, At::None);
    }
}

/// One candidate of CSWSObject::GetNearestObjectByName: an object of the area list
/// the game could look up, in the list's order.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub id: u32,
    pub area: u32,
    pub tag: Vec<u8>,
    pub position: [f32; 3],
    pub ignores_range: bool,
}

/// CSWSObject::GetNearestObjectByName over the area's objects as they come
/// (GetFirstObjectInArea / GetNextObjectInArea): None for an empty tag or no area; else the
/// last object the game's loop took. The loop's quirk is kept: once one is taken (any first
/// one without a range), the bar becomes its distance, not its squared distance, while the
/// candidates are still measured squared.
pub fn nearest_by_name(from_area: u32, from: [f32; 3], tag: &[u8], range: f32, objects: &[Candidate]) -> u32 {
    if from_area == 0 || tag.is_empty() {
        return INVALID_OBJECT;
    }
    let mut taken = range != 0.0;
    let mut bar = (range as f64 * range as f64) as f32;
    let mut best = INVALID_OBJECT;
    for o in objects {
        if o.area != from_area || !o.tag.eq_ignore_ascii_case(tag) {
            continue;
        }
        let d = [from[0] - o.position[0], from[1] - o.position[1], from[2] - o.position[2]];
        let d2 = ((d[0] as f64 * d[0] as f64 + d[1] as f64 * d[1] as f64) + d[2] as f64 * d[2] as f64) as f32;
        if !taken || d2 <= bar || o.ignores_range {
            bar = (d2 as f64).sqrt() as f32;
            best = o.id;
            taken = true;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: u32, tag: &[u8], x: f32) -> Candidate {
        Candidate { id, area: 1, tag: tag.to_vec(), position: [x, 0.0, 0.0], ignores_range: false }
    }

    #[test]
    fn nearest_keeps_the_games_bar() {
        // In range (10 m): the first at 3 m is taken, the bar becomes 3 (a distance); the one at
        // 1.5 m (2.25 squared) passes it, then the bar is 1.5; the one at 1.4 m (1.96) doesn't.
        let objects = [c(1, b"A", 3.0), c(2, b"a", 1.5), c(3, b"A", 1.4)];
        assert_eq!(nearest_by_name(1, [0.0; 3], b"a", 10.0, &objects), 2);
        // Without a range the first is always taken.
        assert_eq!(nearest_by_name(1, [0.0; 3], b"a", 0.0, &[c(1, b"A", 500.0)]), 1);
        assert_eq!(nearest_by_name(1, [0.0; 3], b"", 0.0, &[c(1, b"", 1.0)]), INVALID_OBJECT);
        assert_eq!(nearest_by_name(1, [0.0; 3], b"a", 10.0, &[c(1, b"A", 11.0)]), INVALID_OBJECT);
    }

    #[test]
    fn exo_strings_compare_null_as_empty() {
        assert!(exo_eq(None, b""));
        assert!(!exo_eq(None, b"x"));
        assert!(exo_eq(Some(b"Ab"), b"Ab"));
        assert!(!exo_eq(Some(b"Ab"), b"ab"));
    }
}
