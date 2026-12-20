//! CGameObjectArray: the server's table of its game objects by id, as
//! the game keeps it. The server's is CGameObjectArray(1) (CServerExoAppInternal's
//! of the server app's internal object): 0x2000 buckets; a client's object array is another one.
//!
//! - [`GameObjectArray::destroy`]: bucket by bucket, while the chain
//! has a head, its object's deleting destructor is called - which may delete the
//! object's own node, through its destructor's Delete - and the head is unlinked and freed only if
//! it is still the same node.
//!
//! The counters are tsl-world's [`ObjectIds`] (LoadGIT's), so a world can hand them to the table and
//! back. A bucket past the table (a second-half id in a small table: the game reads and writes past
//! its array) answers [`OutOfTable`] instead.

use tsl_world::ObjectIds;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// The functions' answers (the byte in al).
pub mod answer {
    pub const DONE: u8 = 0;
    /// An id AddObjectAtPos / AddExternalObject refuses; Delete / GetGameObject: no such id.
    pub const NOT_THERE: u8 = 1;
    /// A null object.
    pub const NO_OBJECT: u8 = 4;
}

/// The buckets of each half.
pub const HALF: usize = 0x1000;

/// A node (12 bytes): the id (the low 31 bits, as the add functions store it) and the object.
#[derive(Clone, Copy, Debug)]
pub struct Entry<T> {
    pub id: u32,
    pub object: T,
    /// Which node this is (the game compares node pointers; equal ids and objects can be two nodes).
    node: u64,
}

impl<T: PartialEq> PartialEq for Entry<T> {
    fn eq(&self, other: &Entry<T>) -> bool {
        self.id == other.id && self.object == other.object
    }
}

/// A bucket the game would read or write past its array (a second-half id in a 0x1000-bucket table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutOfTable;

/// A CGameObjectArray of objects `T` (the game's are pointers).
#[derive(Clone, Debug)]
pub struct GameObjectArray<T> {
    /// +0: the chains, highest id first.
    pub buckets: Vec<Vec<Entry<T>>>,
    /// +4...
    pub ids: ObjectIds,
    /// : the constructor's argument (non-zero: 0x2000 buckets).
    pub large: u32,
    nodes: u64,
}

/// The bucket of an id as AddObjectAtPos, Delete and GetGameObject find it: the top bit's half,
/// then the low 12 bits.
pub fn bucket_of(id: u32) -> usize {
    (id >> 31) as usize * HALF + (id & 0xfff) as usize
}

impl<T: Copy + PartialEq> GameObjectArray<T> {
    /// CGameObjectArray::CGameObjectArray(large).
    pub fn new(large: u32) -> GameObjectArray<T> {
        let n = if large == 0 { HALF } else { 2 * HALF };
        GameObjectArray { buckets: vec![Vec::new(); n], ids: ObjectIds::default(), large, nodes: 0 }
    }

    fn node(&mut self, id: u32, object: T) -> Entry<T> {
        self.nodes += 1;
        Entry { id, object, node: self.nodes }
    }

    /// The chain walk every add makes: past every node whose id is higher, so the new node goes in
    /// front of the first one with an id as high or lower.
    fn insert_at(chain: &[Entry<T>], id: u32) -> usize {
        chain.iter().position(|e| e.id <= id).unwrap_or(chain.len())
    }

    /// CGameObjectArray::AddObjectAtPos(id, object).
    pub fn add_object_at_pos(&mut self, id: u32, object: Option<T>) -> Result<u8, OutOfTable> {
        let Some(object) = object else { return Ok(answer::NO_OBJECT) };
        let masked = id & 0x7fff_ffff;
        let half = (id >> 31) as usize;
        let bucket = bucket_of(id);
        // The game reads the bucket's head here, before the checks; it doesn't use it.
        let next = if masked & 0x7f00_0000 == 0 {
            if self.ids.next_object[half] <= masked {
                self.ids.next_object[half] = masked + 1;
            }
            self.ids.next_object[half]
        } else {
            if masked < 0x7f00_0001 {
                return Ok(answer::NOT_THERE);
            }
            if masked <= self.ids.next_char[half] {
                self.ids.next_char[half] = masked - 1;
            }
            self.ids.next_char[half]
        };
        if bucket >= self.buckets.len() {
            return Err(OutOfTable);
        }
        let entry = self.node(masked, object);
        let chain = &mut self.buckets[bucket];
        let at = Self::insert_at(chain, masked);
        if at < chain.len() && chain[at].id == masked {
            // The new node is freed; the object already there goes in again at the counter.
            let existing = chain[at].object;
            let again = if half != 0 { next | 0x8000_0000 } else { next };
            return self.add_object_at_pos(again, Some(existing));
        }
        chain.insert(at, entry);
        Ok(answer::DONE)
    }

    /// CGameObjectArray::AddExternalObject(&id, object): the id comes back with its top
    /// bit set.
    pub fn add_external_object(&mut self, id: &mut u32, object: Option<T>) -> Result<u8, OutOfTable> {
        let Some(object) = object else { return Ok(answer::NO_OBJECT) };
        let raw = *id;
        let masked = raw & 0x7fff_ffff;
        let bucket = (raw & 0xfff) as usize + HALF;
        if raw & 0x7f00_0000 == 0 {
            if self.ids.next_object[1] <= masked {
                self.ids.next_object[1] = masked + 1;
            }
        } else {
            if masked < 0x7f00_0001 {
                return Ok(answer::NOT_THERE);
            }
            if masked <= self.ids.next_char[1] {
                self.ids.next_char[1] = masked - 1;
            }
        }
        if bucket >= self.buckets.len() {
            return Err(OutOfTable);
        }
        let entry = self.node(masked, object);
        let chain = &mut self.buckets[bucket];
        let at = Self::insert_at(chain, masked);
        chain.insert(at, entry);
        *id |= 0x8000_0000;
        Ok(answer::DONE)
    }

    /// CGameObjectArray::AddInternalObject(&id, object, player character): the new id
    /// written to `id`.
    pub fn add_internal_object(&mut self, id: &mut u32, object: Option<T>, player: bool) -> Result<u8, OutOfTable> {
        let Some(object) = object else { return Ok(answer::NO_OBJECT) };
        if !player {
            *id = self.ids.next_object[0];
            self.ids.next_object[0] = self.ids.next_object[0].wrapping_add(1);
        } else {
            *id = self.ids.next_char[0];
            self.ids.next_char[0] = self.ids.next_char[0].wrapping_sub(1);
        }
        let bucket = (*id & 0xfff) as usize;
        let entry = self.node(*id, object);
        let chain = &mut self.buckets[bucket];
        let at = Self::insert_at(chain, *id);
        chain.insert(at, entry);
        Ok(answer::DONE)
    }

    /// CGameObjectArray::Delete(id, &object): (the answer, the object the node held).
    pub fn delete(&mut self, id: u32) -> Result<(u8, Option<T>), OutOfTable> {
        let bucket = bucket_of(id);
        let chain = self.buckets.get_mut(bucket).ok_or(OutOfTable)?;
        match chain.iter().position(|e| e.id == id & 0x7fff_ffff) {
            Some(i) => Ok((answer::DONE, Some(chain.remove(i).object))),
            None => Ok((answer::NOT_THERE, None)),
        }
    }

    /// CGameObjectArray::Delete(id): the two-argument Delete with a local for the object.
    pub fn delete_id(&mut self, id: u32) -> Result<u8, OutOfTable> {
        self.delete(id).map(|(a, _)| a)
    }

    /// CGameObjectArray::GetGameObject(id, &object): (the answer, the object or None for
    /// the 0 it writes).
    pub fn get_game_object(&self, id: u32) -> Result<(u8, Option<T>), OutOfTable> {
        let chain = self.buckets.get(bucket_of(id)).ok_or(OutOfTable)?;
        match chain.iter().find(|e| e.id == id & 0x7fff_ffff) {
            Some(e) => Ok((answer::DONE, Some(e.object))),
            None => Ok((answer::NOT_THERE, None)),
        }
    }

    /// ~CGameObjectArray: each chain emptied from its head, each object's deleting
    /// destructor called first (`delete` may change the table: the object's destructor deletes its
    /// own node); the head is unlinked only if it is still the node it was.
    pub fn destroy(mut self, mut delete: impl FnMut(T, &mut GameObjectArray<T>)) {
        for b in 0..self.buckets.len() {
            while let Some(head) = self.buckets[b].first().copied() {
                delete(head.object, &mut self);
                if self.buckets[b].first().is_some_and(|e| e.node == head.node) {
                    self.buckets[b].remove(0);
                }
            }
        }
    }

    /// A bucket's chain as a table holds it (highest id first), as new nodes: for a world that
    /// copies the game's chains in. False for a bucket past the table.
    pub fn set_chain(&mut self, bucket: usize, chain: &[(u32, T)]) -> bool {
        if bucket >= self.buckets.len() {
            return false;
        }
        let entries: Vec<Entry<T>> = chain.iter().map(|&(id, object)| self.node(id, object)).collect();
        self.buckets[bucket] = entries;
        true
    }

    /// Every node, bucket by bucket in chain order: (bucket, id, object).
    pub fn nodes(&self) -> Vec<(usize, u32, T)> {
        self.buckets.iter().enumerate().flat_map(|(b, chain)| chain.iter().map(move |e| (b, e.id, e.object))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(a: &GameObjectArray<u32>, bucket: usize) -> Vec<(u32, u32)> {
        a.buckets[bucket].iter().map(|e| (e.id, e.object)).collect()
    }

    #[test]
    fn the_constructor_s_counters() {
        let a: GameObjectArray<u32> = GameObjectArray::new(1);
        assert_eq!(a.buckets.len(), 0x2000);
        assert_eq!(a.ids, ObjectIds { next_object: [0, 0], next_char: [0x7fff_ffff, 0x7fff_ffff] });
        let small: GameObjectArray<u32> = GameObjectArray::new(0);
        assert_eq!(small.buckets.len(), 0x1000);
    }

    #[test]
    fn internal_objects_count_up_and_characters_down() {
        let mut a = GameObjectArray::new(1);
        let mut id = 0;
        assert_eq!(a.add_internal_object(&mut id, Some(10), false), Ok(0));
        assert_eq!(id, 0);
        assert_eq!(a.add_internal_object(&mut id, Some(11), true), Ok(0));
        assert_eq!(id, 0x7fff_ffff);
        assert_eq!(a.add_internal_object(&mut id, None, false), Ok(4));
        assert_eq!(a.ids.next_object[0], 1, "a null object takes no id");
        assert_eq!(a.get_game_object(0x7fff_ffff), Ok((0, Some(11))));
        assert_eq!(a.get_game_object(1), Ok((1, None)));
    }

    #[test]
    fn chains_are_sorted_highest_first() {
        let mut a = GameObjectArray::new(1);
        for id in [0x1005, 0x5, 0x3005, 0x2005] {
            assert_eq!(a.add_object_at_pos(id, Some(id + 1)), Ok(0));
        }
        assert_eq!(chain(&a, 5), [(0x3005, 0x3006), (0x2005, 0x2006), (0x1005, 0x1006), (5, 6)]);
        assert_eq!(a.ids.next_object[0], 0x3006);
    }

    #[test]
    fn a_saved_id_at_pos_keeps_the_counters_past_it() {
        let mut a = GameObjectArray::new(1);
        assert_eq!(a.add_object_at_pos(0x40, Some(1)), Ok(0));
        let mut id = 0;
        a.add_internal_object(&mut id, Some(2), false).unwrap();
        assert_eq!(id, 0x41);
        assert_eq!(a.add_object_at_pos(0x7fff_fff0, Some(3)), Ok(0));
        a.add_internal_object(&mut id, Some(4), true).unwrap();
        assert_eq!(id, 0x7fff_ffef);
        assert_eq!(a.add_object_at_pos(INVALID, Some(5)), Ok(1), "OBJECT_INVALID is refused");
        assert_eq!(a.add_object_at_pos(0x40, None), Ok(4));
    }

    #[test]
    fn a_duplicate_id_puts_the_old_object_again_at_the_counter() {
        let mut a = GameObjectArray::new(1);
        a.add_object_at_pos(7, Some(100)).unwrap();
        a.add_object_at_pos(9, Some(101)).unwrap();
        // Id 7 again, with another object: the counter is 10, so the object already at 7 goes in at
        // 10 as well, and the new object is nowhere.
        assert_eq!(a.add_object_at_pos(7, Some(200)), Ok(0));
        assert_eq!(a.get_game_object(7), Ok((0, Some(100))));
        assert_eq!(a.get_game_object(10), Ok((0, Some(100))));
        assert!(a.nodes().iter().all(|n| n.2 != 200));
        assert_eq!(a.ids.next_object[0], 11);
        // A second-half duplicate is put back with the top bit.
        a.add_object_at_pos(0x8000_0003, Some(300)).unwrap();
        a.add_object_at_pos(0x8000_0003, Some(301)).unwrap();
        assert_eq!(a.get_game_object(0x8000_0004), Ok((0, Some(300))));
        assert_eq!(a.ids.next_object[1], 5);
    }

    #[test]
    fn external_objects_take_the_second_half_and_the_top_bit() {
        let mut a = GameObjectArray::new(1);
        let mut id = 0x22;
        assert_eq!(a.add_external_object(&mut id, Some(1)), Ok(0));
        assert_eq!(id, 0x8000_0022);
        assert_eq!(a.ids.next_object, [0, 0x23]);
        assert_eq!(a.get_game_object(0x8000_0022), Ok((0, Some(1))));
        assert_eq!(a.get_game_object(0x22), Ok((1, None)));
        // No duplicate test: a second node in front of the first.
        let mut again = 0x22;
        a.add_external_object(&mut again, Some(2)).unwrap();
        assert_eq!(chain(&a, 0x1022), [(0x22, 2), (0x22, 1)]);
        let mut char_id = 0x7f00_0000;
        assert_eq!(a.add_external_object(&mut char_id, Some(3)), Ok(1));
    }

    #[test]
    fn delete_unlinks_the_first_node_of_the_id() {
        let mut a = GameObjectArray::new(1);
        a.add_object_at_pos(0x1001, Some(1)).unwrap();
        a.add_object_at_pos(0x0001, Some(2)).unwrap();
        assert_eq!(a.delete(0x1001), Ok((0, Some(1))));
        assert_eq!(a.delete(0x1001), Ok((1, None)));
        assert_eq!(a.delete_id(1), Ok(0));
        assert!(a.buckets[1].is_empty());
        let small: GameObjectArray<u32> = GameObjectArray::new(0);
        assert_eq!(small.get_game_object(0x8000_0001), Err(OutOfTable));
    }

    #[test]
    fn destroy_leaves_a_node_its_object_deleted_itself() {
        let mut a = GameObjectArray::new(1);
        for id in [1, 0x1001, 2] {
            a.add_object_at_pos(id, Some(id)).unwrap();
        }
        let mut deleted = Vec::new();
        a.destroy(|object, table| {
            deleted.push(object);
            // An object's destructor deletes its own id (CSWSObject's does).
            if object == 0x1001 {
                table.delete_id(0x1001).unwrap();
            }
        });
        assert_eq!(deleted, [0x1001, 1, 2]);
    }
}
