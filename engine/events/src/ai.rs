//! The AI master's five lists of objects by AI level (CServerAIMaster +4 + level * 0x10, each a
//! CServerAIList: a CExoArrayList of ids and the round-robin's position, -1 at first).
//! An object's level is CSWSObject (-1: in no list).
//!
//! - AddObject: a level outside 0..=4, or no object, answers 0; an object already in
//! a list leaves it first (RemoveObject); then (AddUnique: onto the end unless
//! already there, answering 1) and the level noted.
//! - RemoveObject: an object in a list leaves it (CServerAIList::RemoveObject: the
//! entry deleted and the ones after moved down - the position stays where it was) and its
//! level becomes -1; one in none answers 0.
//! - SetAILevel: the same level answers 1 at once; a level outside 0..=4 answers 0
//! otherwise AddObject.
//! - : the round-robin - the position moves on one (back to 0 past the end) and the
//! object there is the next to update; an empty list, an id that isn't an object any more or
//! one of type 4 or below (an area or the module) answers none.

use std::collections::HashMap;

/// The AI levels.
pub const LEVELS: usize = 5;

/// What AddObject, RemoveObject and SetAILevel do to the game, in its terms.
pub trait AiObjects {
    /// CSWSObject : the object's level (-1: in no list).
    fn level(&mut self, object: u32) -> i32;
    fn set_level(&mut self, object: u32, level: i32);
    /// CServerAIList::RemoveObject on `level`'s list.
    fn list_remove(&mut self, level: usize, object: u32);
    /// (CExoArrayList<DWORD>::AddUnique) on `level`'s list.
    fn list_add(&mut self, level: usize, object: u32);
}

/// CServerAIMaster::AddObject; `object` None for a null pointer.
pub fn add_object<A: AiObjects + ?Sized>(a: &mut A, object: Option<u32>, level: i32) -> i32 {
    let Some(object) = object.filter(|_| (0..LEVELS as i32).contains(&level)) else { return 0 };
    if a.level(object) != -1 {
        remove_object(a, object);
    }
    a.list_add(level as usize, object);
    a.set_level(object, level);
    1
}

/// CServerAIMaster::RemoveObject.
pub fn remove_object<A: AiObjects + ?Sized>(a: &mut A, object: u32) -> i32 {
    let level = a.level(object);
    if !(0..LEVELS as i32).contains(&level) {
        return 0;
    }
    a.list_remove(level as usize, object);
    a.set_level(object, -1);
    1
}

/// CServerAIMaster::SetAILevel.
pub fn set_ai_level<A: AiObjects + ?Sized>(a: &mut A, object: u32, level: i32) -> i32 {
    if a.level(object) == level {
        return 1;
    }
    if !(0..LEVELS as i32).contains(&level) {
        return 0;
    }
    add_object(a, Some(object), level)
}

/// step on a list of `count` entries at `position`: the new position, or None
/// for an empty list (the position untouched).
pub fn next_position(count: usize, position: i32) -> Option<i32> {
    if count == 0 {
        return None;
    }
    let p = position.wrapping_add(1);
    Some(if p >= count as i32 { 0 } else { p })
}

/// The five lists as tsl-sim keeps them.
#[derive(Clone, Debug)]
pub struct AiLists {
    pub lists: [Vec<u32>; LEVELS],
    pub positions: [i64; LEVELS],
    /// Each object's level.
    pub levels: HashMap<u32, usize>,
}

impl Default for AiLists {
    fn default() -> AiLists {
        AiLists { lists: Default::default(), positions: [-1; LEVELS], levels: Default::default() }
    }
}

impl AiObjects for AiLists {
    fn level(&mut self, object: u32) -> i32 {
        self.levels.get(&object).map_or(-1, |&l| l as i32)
    }

    fn set_level(&mut self, object: u32, level: i32) {
        if level < 0 {
            self.levels.remove(&object);
        } else {
            self.levels.insert(object, level as usize);
        }
    }

    fn list_remove(&mut self, level: usize, object: u32) {
        let list = &mut self.lists[level];
        if let Some(at) = list.iter().position(|&o| o == object) {
            list.remove(at);
        }
    }

    fn list_add(&mut self, level: usize, object: u32) {
        let list = &mut self.lists[level];
        if !list.contains(&object) {
            list.push(object);
        }
    }
}

impl AiLists {
    /// CServerAIMaster::AddObject.
    pub fn add(&mut self, id: u32, level: usize) -> bool {
        add_object(self, Some(id), level as i32) == 1
    }

    /// CServerAIMaster::RemoveObject.
    pub fn remove(&mut self, id: u32) -> bool {
        remove_object(self, id) == 1
    }

    /// CServerAIMaster::SetAILevel.
    pub fn set_level(&mut self, id: u32, level: usize) -> bool {
        set_ai_level(self, id, level as i32) == 1
    }

    /// without the object lookup: the position moves on one and the id there is
    /// the next to update; None for an empty list.
    pub fn next(&mut self, level: usize) -> Option<u32> {
        let list = &self.lists[level];
        let p = next_position(list.len(), self.positions[level] as i32)?;
        self.positions[level] = p as i64;
        Some(list[p as usize])
    }

    /// One frame's turn of a level with no event falling due and time to spare: from the object
    /// after where the last frame left off, round the list once. The level ends when the
    /// position comes back to the first object it updated - one step past a full round, so the
    /// next frame starts one object further on.
    pub fn turn(&mut self, level: usize) -> Vec<u32> {
        let mut order = Vec::new();
        let Some(first) = self.next(level) else { return order };
        order.push(first);
        while let Some(id) = self.next(level) {
            if id == first {
                break;
            }
            order.push(id);
        }
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_lists_go_round_robin() {
        let mut ai = AiLists::default();
        for id in [10, 11, 12] {
            ai.add(id, 2);
        }
        assert_eq!(ai.turn(2), [10, 11, 12]);
        assert_eq!(ai.turn(2), [11, 12, 10]);
        // 11 leaves the list where the position is (at it): the next turn starts after it.
        ai.set_level(11, 4);
        assert_eq!(ai.turn(2), [10, 12]);
        assert_eq!(ai.turn(4), [11]);
        assert!(ai.turn(0).is_empty());
    }

    #[test]
    fn a_removal_before_the_position_leaves_the_position_where_it_was() {
        let mut ai = AiLists::default();
        for id in [10, 11, 12] {
            ai.add(id, 1);
        }
        assert_eq!(ai.next(1), Some(10));
        assert_eq!(ai.next(1), Some(11));
        // 10 leaves: the list is [11, 12] and the position is still 1, so the next step is index
        // 2, past the end: back to 0, and 11 is updated again.
        ai.remove(10);
        assert_eq!(ai.lists[1], [11, 12]);
        assert_eq!(ai.positions[1], 1);
        assert_eq!(ai.next(1), Some(11));
    }

    #[test]
    fn levels_out_of_range_and_the_same_level() {
        let mut ai = AiLists::default();
        assert_eq!(add_object(&mut ai, Some(5), 5), 0);
        assert_eq!(add_object(&mut ai, None, 1), 0);
        assert_eq!(set_ai_level(&mut ai, 5, -1), 1, "already at -1 (in no list)");
        assert_eq!(set_ai_level(&mut ai, 5, 7), 0);
        assert_eq!(set_ai_level(&mut ai, 5, 3), 1);
        assert_eq!(ai.lists[3], [5]);
        assert_eq!(remove_object(&mut ai, 5), 1);
        assert_eq!(remove_object(&mut ai, 5), 0);
    }
}
