//! GetFirstObjectInShape / GetNextObjectInShape: the
//! walk over the module area's object list from where the last
//! call stopped, and the shape tests, at the game's float steps.

use super::kind_in_mask;
use super::nearest::{Placed, first_index_by_x};
use crate::builtins::{magnitude, normalize};

/// The script's SHAPE_* values as the handler's switch has them; any other value is a sphere
/// (SHAPE_SPHERE is 4).
pub const SPELLCYLINDER: i32 = 0;
pub const CONE: i32 = 1;
pub const CUBE: i32 = 2;
pub const SPELLCONE: i32 = 3;

/// What a call asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Query {
    pub shape: i32,
    pub size: f32,
    /// The location argument's position.
    pub center: [f32; 3],
    /// The origin: the vector argument, except that for SPELLCYLINDER and SPELLCONE the
    /// caller's own position replaces it when the caller object exists.
    pub origin: [f32; 3],
    /// OBJECT_TYPE_* bits.
    pub filter: i32,
}

/// Where the walk starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    /// GetFirstObjectInShape: the first entry at or past the shape's least x.
    First,
    /// GetNextObjectInShape: the entry after this one.
    After(i32),
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// dotProd: (x1 x2 + y1 y2) + z1 z2 at extended precision, stored as a float.
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] as f64 * b[0] as f64 + a[1] as f64 * b[1] as f64) + a[2] as f64 * b[2] as f64) as f32
}

pub fn lineproject(a: [f32; 3], b: [f32; 3], p: [f32; 3]) -> [f32; 3] {
    let w = f64::from;
    let d = sub(b, a);
    let mut t = ((w(d[0] * d[0]) + w(d[1] * d[1])) + w(d[2] * d[2])) as f32;
    if t != 0.0 {
        let v = sub(p, a);
        let n = (w(v[2]) * w(d[2]) + (w(v[1]) * w(d[1]) + w(v[0]) * w(d[0]))) as f32;
        t = (w(n) / w(t)) as f32;
    }
    std::array::from_fn(|i| t * d[i] + a[i])
}

/// The x range the walk covers, and the centre the tests use (for SPELLCYLINDER the axis'
/// far end, origin + direction * size).
fn extent(q: &Query) -> (f32, f32, [f32; 3]) {
    let Query { shape, size, center, origin, .. } = *q;
    match shape {
        SPELLCYLINDER => {
            let mut dir = normalize(sub(center, origin));
            if (dot(dir, dir) as f64) < 1e-4_f32 as f64 {
                dir = [0.0, 1.0, 0.0];
            }
            let end = [origin[0] + size * dir[0], origin[1] + size * dir[1], origin[2] + size * dir[2]];
            // The side step: (-y, x, z) of the direction, 1.5 long.
            let side = [1.5 * -dir[1], 1.5 * dir[0], 1.5 * dir[2]];
            let xs = [origin[0] + side[0], origin[0] - side[0], end[0] + side[0], end[0] - side[0]];
            let (mut lo, mut hi) = (xs[0], xs[0]);
            for &x in &xs[1..] {
                if x < lo {
                    lo = x;
                }
                if hi < x {
                    hi = x;
                }
            }
            (lo, hi, end)
        }
        CONE | SPELLCONE => {
            let (lo, hi) = if origin[0] <= center[0] { (origin[0], center[0]) } else { (center[0], origin[0]) };
            (lo - size, hi + size, center)
        }
        _ => (center[0] - size, center[0] + size, center),
    }
}

/// Whether a thing at `at` is inside the shape; `end` is the centre `extent` returned.
fn inside(q: &Query, end: [f32; 3], at: [f32; 3]) -> bool {
    let Query { shape, size, origin, .. } = *q;
    let squared = size * size;
    match shape {
        SPELLCYLINDER => {
            let d = sub(at, origin);
            if dot(d, d) > squared {
                return false;
            }
            let toward = normalize(sub(at, origin));
            let axis = normalize(sub(end, origin));
            if dot(axis, toward) < 0.0 {
                return false;
            }
            let off = sub(at, lineproject(origin, end, at));
            dot(off, off) <= 2.25
        }
        CONE => {
            let projected = lineproject(origin, end, at);
            let off = sub(at, projected);
            let toward = normalize(sub(at, origin));
            let axis = normalize(sub(end, origin));
            if dot(axis, toward) <= 0.0 {
                return false;
            }
            // The magnitude of the projected point itself (not of its offset from the origin).
            let width = ((size as f64 / magnitude(sub(end, origin)) as f64) * magnitude(projected) as f64) as f32;
            dot(off, off) <= width * width
        }
        CUBE => (0..3).all(|i| {
            let (p, c, s) = (at[i] as f64, end[i] as f64, size as f64);
            p <= c + s && p >= c - s
        }),
        SPELLCONE => {
            let toward = normalize(sub(at, origin));
            let axis = normalize(sub(end, origin));
            // 0.866 as the float the compiler stored, widened.
            if (dot(axis, toward) as f64) < 0.866_f32 as f64 {
                return false;
            }
            let along = sub(lineproject(origin, end, at), origin);
            dot(along, along) <= squared
        }
        _ => {
            let d = sub(at, end);
            dot(d, d) <= squared
        }
    }
}

/// The index the call stops at in the area's list, `kinds` giving each entry's type byte (an
/// entry's position is `list[i].at`; one without is taken to be at the last position seen,
/// (0, 0, 0) before any - the game's stale local). Some(None): the call answers
/// OBJECT_INVALID and writes nothing. None: not modelled (an entry without an object that the
/// filter would read the type of, a negative walk index).
pub fn search(list: &[Placed], kinds: &[u8], start: Start, q: &Query) -> Option<Option<usize>> {
    let (min_x, max_x, end) = extent(q);
    let count = list.len() as i32;
    let from = match start {
        Start::First => match first_index_by_x(list, min_x)? {
            Some(i) => i as i32,
            None => return Some(None),
        },
        Start::After(last) => {
            let next = last.wrapping_add(1);
            if next == count {
                return Some(None);
            }
            if next < 0 {
                return None;
            }
            next
        }
    };
    let mut at = [0.0f32; 3];
    for i in from.max(0)..count {
        let entry = list.get(i as usize)?;
        if let Some(p) = entry.at {
            at = p;
        }
        if max_x < at[0] {
            return Some(None);
        }
        if entry.at.is_none() {
            if q.filter & 0x3ff != 0 {
                return None;
            }
            continue;
        }
        let kind = *kinds.get(i as usize)?;
        if !kind_in_mask(q.filter, kind) {
            continue;
        }
        if inside(q, end, at) {
            return Some(Some(i as usize));
        }
    }
    Some(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(id: u32, x: f32, y: f32) -> Placed {
        Placed { id, at: Some([x, y, 0.0]) }
    }

    fn walk(list: &[Placed], kinds: &[u8], q: &Query) -> Vec<u32> {
        let mut found = Vec::new();
        let mut start = Start::First;
        while let Some(Some(i)) = search(list, kinds, start, q) {
            found.push(list[i].id);
            start = Start::After(i as i32);
        }
        found
    }

    fn query(shape: i32, size: f32, center: [f32; 3], origin: [f32; 3], filter: i32) -> Query {
        Query { shape, size, center, origin, filter }
    }

    #[test]
    fn lineproject_rounds_where_game_stores() {
        let p = lineproject([-0.6488838, -26.525541, 10.398762], [-18.901653, -19.519894, -28.93776], [-26.299603, 20.327484, 13.247723]);
        assert_eq!(p, [-7.1225123, -24.04088, -3.5525475]);
        // A line of no length: the parameter stays the square, 0, and the point is `a`.
        assert_eq!(lineproject([1.0, 2.0, 3.0], [1.0, 2.0, 3.0], [9.0; 3]), [1.0, 2.0, 3.0]);
    }

    #[test]
    fn a_sphere_finds_creatures_inside_in_list_order() {
        let list = [at(1, 0.0, 0.0), at(2, 1.0, 3.0), at(3, 2.0, -4.5), at(4, 3.0, 0.5), at(5, 9.0, 0.0)];
        let kinds = [5, 5, 5, 5, 5];
        let q = query(4, 4.0, [2.0, 0.0, 0.0], [0.0; 3], 1);
        // 3 is 4.5 away (outside); 5 is past x + size, which ends the walk.
        assert_eq!(walk(&list, &kinds, &q), [1, 2, 4]);
        // A shape no case names is a sphere too.
        assert_eq!(walk(&list, &kinds, &query(7, 4.0, [2.0, 0.0, 0.0], [0.0; 3], 1)), [1, 2, 4]);
    }

    #[test]
    fn the_type_mask_picks_kinds() {
        let list = [at(1, 0.0, 0.0), at(2, 0.5, 0.0), at(3, 1.0, 0.0), at(4, 1.5, 0.0)];
        let kinds = [5, 9, 10, 6];
        let c = [0.0; 3];
        assert_eq!(walk(&list, &kinds, &query(4, 5.0, c, c, 1)), [1]);
        assert_eq!(walk(&list, &kinds, &query(4, 5.0, c, c, 0x40 | 0x8)), [2, 3]);
        assert_eq!(walk(&list, &kinds, &query(4, 5.0, c, c, 0x7fff)), [1, 2, 3, 4]);
        assert_eq!(walk(&list, &kinds, &query(4, 5.0, c, c, 0)), Vec::<u32>::new());
    }

    #[test]
    fn a_cube_is_a_box_and_a_spell_cone_points_from_the_caster() {
        let list = [at(1, -3.0, 0.0), at(2, 1.0, 4.0), at(3, 2.0, 0.2), at(4, 6.0, 1.0), at(5, 7.0, 0.0)];
        let kinds = [5; 5];
        // The cube: 1 is 3 from x = 1 (outside half-size 2), 2 is 4 off in y.
        assert_eq!(walk(&list, &kinds, &query(CUBE, 2.0, [1.0, 0.0, 0.0], [0.0; 3], 1)), [3]);
        // A spell cone from the origin toward +x, reach 6.5 along the axis: 3 and 4 are in;
        // 2 is 76 degrees off the axis, 5 is 7 along, 1 is behind.
        let cone = query(SPELLCONE, 6.5, [10.0, 0.0, 0.0], [0.0; 3], 1);
        assert_eq!(walk(&list, &kinds, &cone), [3, 4]);
    }

    #[test]
    fn a_spell_cylinder_is_a_strip_along_the_axis() {
        let list = [at(1, 1.0, 1.4), at(2, 2.0, -1.6), at(3, 3.0, 0.0), at(4, 5.0, 0.0)];
        let kinds = [5; 4];
        // Toward +x, 4 long, 1.5 either side: 1 is in, 2 is 1.6 off, 4 is 5 away.
        let q = query(SPELLCYLINDER, 4.0, [1.0, 0.0, 0.0], [0.0; 3], 1);
        assert_eq!(walk(&list, &kinds, &q), [1, 3]);
    }

    #[test]
    fn the_walk_resumes_after_the_last_stop_and_ends_at_the_list() {
        let list = [at(1, 0.0, 0.0), at(2, 0.0, 0.0)];
        let q = query(4, 1.0, [0.0; 3], [0.0; 3], 1);
        assert_eq!(search(&list, &[5, 5], Start::After(0), &q), Some(Some(1)));
        assert_eq!(search(&list, &[5, 5], Start::After(1), &q), Some(None));
    }
}
