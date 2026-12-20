//! The capacity is kept because the game's callers read it and
//! because Add's growth depends on it. The elements are whatever the list holds (pointers in the
//! game: an effect, a looping visual, an object id).

/// A CExoArrayList<T>.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExoArray<T> {
    pub items: Vec<T>,
    /// +8: the capacity Allocate last set.
    pub capacity: u32,
    /// Whether +0 points at a block (Free clears it; Allocate sets it).
    pub allocated: bool,
}

impl<T> Default for ExoArray<T> {
    fn default() -> ExoArray<T> {
        ExoArray { items: Vec::new(), capacity: 0, allocated: false }
    }
}

impl<T: Clone + PartialEq> ExoArray<T> {
    /// CExoArrayList::CExoArrayList(0): no block, count and capacity 0.
    pub fn new() -> ExoArray<T> {
        ExoArray { items: Vec::new(), capacity: 0, allocated: false }
    }

    /// The count (+4).
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// (Allocate): the capacity set, a new block of that many elements, the count's
    /// elements copied over (the game copies the count's worth even past a smaller capacity), the old
    /// block freed.
    pub fn allocate(&mut self, capacity: u32) {
        self.capacity = capacity;
        self.allocated = true;
    }

    /// (Add): a full list (count == capacity) is reallocated to 16 elements, or to twice
    /// its capacity, then the element goes at the count's index.
    pub fn add(&mut self, value: T) {
        if self.items.len() as u32 == self.capacity {
            let grown = if self.capacity == 0 { 0x10 } else { self.capacity << 1 };
            self.allocate(grown);
        }
        self.items.push(value);
    }

    /// (SetSize): 0 frees the block (the capacity 0, when there was one); anything else
    /// allocates that many; then the count is `n`. Elements a larger count reaches are the new
    /// block's leftovers: `fill` stands for them.
    pub fn set_size(&mut self, n: u32, fill: T) {
        if n == 0 {
            if self.allocated {
                self.allocated = false;
                self.capacity = 0;
            }
        } else {
            self.allocate(n);
        }
        self.items.resize(n as usize, fill);
    }

    /// The removal at an index: the count goes down by one and every element from the
    /// index on moves down one place. An index past the count removes nothing (the loop runs from
    /// it to the new count).
    pub fn del_index(&mut self, index: usize) {
        if self.items.is_empty() {
            return;
        }
        if index < self.items.len() {
            self.items.remove(index);
        } else {
            self.items.pop();
        }
    }

    /// CExoArrayList<int>::remove: the first element equal to `value`, if any.
    pub fn remove(&mut self, value: &T) {
        if let Some(i) = self.items.iter().position(|v| v == value) {
            self.del_index(i);
        }
    }

    /// CExoArrayList::Count: how many elements equal `value`.
    pub fn count(&self, value: &T) -> usize {
        self.items.iter().filter(|v| *v == value).count()
    }

    /// Free: the block freed and its pointer cleared; the count and capacity stay.
    pub fn free(&mut self) {
        self.allocated = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_grows_to_16_then_doubles() {
        let mut a: ExoArray<u32> = ExoArray::new();
        let mut capacities = Vec::new();
        for i in 0..40 {
            a.add(i);
            capacities.push(a.capacity);
        }
        assert_eq!(capacities[0], 16);
        assert_eq!(capacities[15], 16);
        assert_eq!(capacities[16], 32);
        assert_eq!(capacities[32], 64);
        assert_eq!(a.len(), 40);
    }

    #[test]
    fn remove_takes_the_first_equal_one_and_moves_the_rest_down() {
        let mut a: ExoArray<u32> = ExoArray::new();
        for v in [5, 7, 5, 9] {
            a.add(v);
        }
        assert_eq!(a.count(&5), 2);
        a.remove(&5);
        assert_eq!(a.items, [7, 5, 9]);
        a.remove(&42);
        assert_eq!(a.items, [7, 5, 9]);
        a.del_index(1);
        assert_eq!(a.items, [7, 9]);
    }

    #[test]
    fn set_size_zero_frees_and_free_keeps_the_count() {
        let mut a: ExoArray<u32> = ExoArray::new();
        a.add(1);
        a.add(2);
        a.free();
        assert_eq!((a.len(), a.capacity, a.allocated), (2, 16, false));
        a.allocate(16);
        a.set_size(0, 0);
        assert_eq!((a.len(), a.capacity, a.allocated), (0, 0, false));
        a.set_size(3, 0);
        assert_eq!((a.len(), a.capacity), (3, 3));
    }
}
