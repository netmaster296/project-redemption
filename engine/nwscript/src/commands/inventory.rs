//! GetFirstItemInInventory / GetNextItemInInventory: a creature's or
//! placeable's walk through its items, into each container and back out. The holder keeps
//! where the walk is (`Walk`); the lists are behind `Items`.

use super::INVALID;

/// An inventory walk as its holder keeps it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Walk {
    /// The main list's next index.
    pub main: u16,
    /// The open container's next index.
    pub bag_index: u16,
    /// The open container (OBJECT_INVALID for none).
    pub bag: u32,
}

impl Default for Walk {
    fn default() -> Walk {
        Walk { main: 0, bag_index: 0, bag: INVALID }
    }
}

/// What the walk asks of the inventories. A list is a handle (0: none).
pub trait Items {
    /// The open container's items, if it is an item the holder has (None: unsure).
    fn bag_list(&self, bag: u32) -> Option<Option<usize>>;
    /// A list's length.
    fn len(&self, list: usize) -> u32;
    /// The item at an index: its id and whether it is a container (inner None: no item;
    /// outer: unsure).
    fn item(&self, list: usize, index: u16) -> Option<Option<(u32, bool)>>;
}

/// One step of the walk: continue the open container if the holder still has it, else the
/// main list; a finished container goes back to the main list; a container found is opened
/// (and returned itself). The item found (OBJECT_INVALID at the end) and the new walk. None
/// where the game would read a missing main list.
pub fn step(items: &impl Items, main_list: usize, mut walk: Walk, first: bool) -> Option<(u32, Walk)> {
    let mut list = main_list;
    let mut index;
    if first {
        index = 0;
        walk = Walk { main: 1, bag_index: 0, bag: INVALID };
    } else {
        match items.bag_list(walk.bag)? {
            Some(bag) => {
                list = bag;
                index = walk.bag_index;
                walk.bag_index = index.wrapping_add(1);
            }
            None => {
                walk.bag = INVALID;
                walk.bag_index = 0;
                index = walk.main;
                walk.main = index.wrapping_add(1);
            }
        }
    }
    if list == 0 {
        return Some((INVALID, walk));
    }
    if items.len(list) <= index as u32 && list != main_list {
        list = main_list;
        index = walk.main;
        walk.main = index.wrapping_add(1);
        walk.bag = INVALID;
        walk.bag_index = 0;
        if list == 0 {
            return None;
        }
    }
    if items.len(list) <= index as u32 {
        return Some((INVALID, walk));
    }
    let Some((id, container)) = items.item(list, index)? else { return Some((INVALID, walk)) };
    if container {
        walk.bag = id;
        walk.bag_index = 0;
    }
    Some((id, walk))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeItems {
        lists: Vec<(usize, Vec<(u32, bool)>)>,
        containers: Vec<(u32, usize)>,
    }

    impl Items for FakeItems {
        fn bag_list(&self, bag: u32) -> Option<Option<usize>> {
            Some(self.containers.iter().find(|c| c.0 == bag).map(|c| c.1))
        }
        fn len(&self, list: usize) -> u32 {
            self.lists.iter().find(|l| l.0 == list).map_or(0, |l| l.1.len() as u32)
        }
        fn item(&self, list: usize, index: u16) -> Option<Option<(u32, bool)>> {
            Some(self.lists.iter().find(|l| l.0 == list).and_then(|l| l.1.get(index as usize).copied()))
        }
    }

    #[test]
    fn walks_into_containers_and_back() {
        // Items 10, 11 (a container holding 20 and 21) and 12.
        let items = FakeItems { lists: vec![(1, vec![(10, false), (11, true), (12, false)]), (2, vec![(20, false), (21, false)])], containers: vec![(11, 2)] };
        let mut walk = Walk { main: 7, bag_index: 7, bag: 99 };
        let mut found = Vec::new();
        for n in 0..7 {
            let (id, next) = step(&items, 1, walk, n == 0).unwrap();
            found.push(id);
            walk = next;
        }
        assert_eq!(found, [10, 11, 20, 21, 12, INVALID, INVALID]);
        assert_eq!(walk, Walk { main: 5, bag_index: 0, bag: INVALID });
        let walk = Walk { main: 2, bag_index: 1, bag: 55 };
        assert_eq!(step(&items, 1, walk, false), Some((12, Walk { main: 3, bag_index: 0, bag: INVALID })));
        assert_eq!(step(&items, 0, walk, false), Some((INVALID, Walk { main: 3, bag_index: 0, bag: INVALID })));
        let finished = Walk { main: 2, bag_index: 2, bag: 11 };
        assert_eq!(step(&items, 0, finished, false), None);
        let empty = FakeItems { lists: vec![(1, vec![(30, true)]), (3, vec![])], containers: vec![(30, 3)] };
        let (id, walk) = step(&empty, 1, Walk { main: 0, bag_index: 0, bag: INVALID }, true).unwrap();
        assert_eq!((id, walk), (30, Walk { main: 1, bag_index: 0, bag: 30 }));
        assert_eq!(step(&empty, 1, walk, false), Some((INVALID, Walk { main: 2, bag_index: 0, bag: INVALID })));
    }
}
