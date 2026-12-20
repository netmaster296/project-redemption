//! CSWGuiExtent: left, top, width, height (ints), and the two functions that combine extents.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Extent {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

impl Extent {
    pub const fn new(left: i32, top: i32, width: i32, height: i32) -> Extent {
        Extent { left, top, width, height }
    }

    pub fn words(&self) -> [u32; 4] {
        [self.left as u32, self.top as u32, self.width as u32, self.height as u32]
    }

    pub fn from_words(w: [u32; 4]) -> Extent {
        Extent::new(w[0] as i32, w[1] as i32, w[2] as i32, w[3] as i32)
    }

    pub fn right(&self) -> i32 {
        self.left.wrapping_add(self.width)
    }

    pub fn bottom(&self) -> i32 {
        self.top.wrapping_add(self.height)
    }

    /// CSWGuiControl::HitCheckMouse's test: inside or on the edge (both ends inclusive).
    pub fn contains_inclusive(&self, x: i32, y: i32) -> bool {
        !(x < self.left || self.right() < x || y < self.top || self.bottom() < y)
    }
}

pub fn intersection(a: Extent, b: Extent) -> Extent {
    let left = if b.left < a.left { a.left } else { b.left };
    let top = if b.top < a.top { a.top } else { b.top };
    let right = if a.right() < b.right() { a.right() } else { b.right() };
    let bottom = if a.bottom() < b.bottom() { a.bottom() } else { b.bottom() };
    Extent::new(left, top, right.wrapping_sub(left), bottom.wrapping_sub(top))
}

pub fn union(a: Extent, b: Extent) -> Extent {
    let left = if a.left < b.left { a.left } else { b.left };
    let top = if a.top < b.top { a.top } else { b.top };
    let right = if b.right() < a.right() { a.right() } else { b.right() };
    let bottom = if b.bottom() < a.bottom() { a.bottom() } else { b.bottom() };
    Extent::new(left, top, right.wrapping_sub(left), bottom.wrapping_sub(top))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_and_bounds() {
        let a = Extent::new(0, 0, 10, 10);
        let b = Extent::new(5, -5, 10, 10);
        assert_eq!(intersection(a, b), Extent::new(5, 0, 5, 5));
        assert_eq!(union(a, b), Extent::new(0, -5, 15, 15));
        // Disjoint extents give a negative overlap.
        assert_eq!(intersection(Extent::new(0, 0, 2, 2), Extent::new(5, 5, 1, 1)), Extent::new(5, 5, -3, -3));
        assert!(a.contains_inclusive(10, 10));
        assert!(!a.contains_inclusive(11, 10));
    }
}
