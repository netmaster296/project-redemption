//! Which objects a player's update considers, and in what order ("The
//! per-player scheduler"): the visibility step (TestObjectVisible), the
//! send-order sort (SortObjectsForGameObjectUpdate) and the category it sorts by
//!
//! All three are pure functions of values the game's getters give. The game's float code is
//! x87 in 53-bit precision (the Windows default): a product of two `f32`s is exact, a sum is
//! rounded to a `double`, and every rounds to `f32`. The helpers here do the same
//! in `f64`, and compare the way the flag tests do (a NaN is never "in range").

use crate::ids::ServerId;

pub const TYPE_CREATURE: u8 = 5;
pub const TYPE_TRIGGER: u8 = 7;
pub const TYPE_WAYPOINT: u8 = 12;
pub const TYPE_STORE: u8 = 14;
/// The range used for a viewer that is not a creature.
pub const DEFAULT_RANGE: f32 = 250.0;
/// The category gives an object the update never sends.
pub const NO_CATEGORY: u32 = 0xff;
/// The sort lists only objects whose type byte is above this.
pub const SORT_MIN_TYPE: u8 = 4;

/// `a - b` the way Vector::operator-= does it: x87 subtract, stored as `f32`.
pub fn sub_f32(a: f32, b: f32) -> f32 {
    (f64::from(a) - f64::from(b)) as f32
}

/// The squared distance both steps use: the vector difference with its z cleared, dotted with
/// itself in x87 order (x*x + y*y, then + z*z) and stored as `f32`.
pub fn distance_squared(object: [f32; 3], viewer: [f32; 3]) -> f32 {
    let x = f64::from(sub_f32(object[0], viewer[0]));
    let y = f64::from(sub_f32(object[1], viewer[1]));
    ((x * x + y * y) + 0.0) as f32
}

/// The viewing range: 250 for a viewer that is not a creature; for a creature the larger of its
/// spot and listen distances (listen only when it is above spot or either is not a number).
/// The getters return their value in x87 return value, so the inputs are `f64`; the range is stored as
/// `f32`.
pub fn range(creature: Option<(f64, f64)>) -> f32 {
    match creature {
        None => DEFAULT_RANGE,
        Some((spot, listen)) => (if listen > spot || listen.is_nan() || spot.is_nan() { listen } else { spot }) as f32,
    }
}

/// The squared range, stored as `f32` (`fmul dword`, `fstp dword`).
pub fn range_squared(range: f32) -> f32 {
    (f64::from(range) * f64::from(range)) as f32
}

/// What reads of the object it tests.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VisObject {
    pub id: u32,
    /// The type byte at + 8.
    pub kind: u8,
    /// + 0x94.
    pub position: [f32; 3],
    /// + 0x260 is not 0 (the object is always sent).
    pub always: bool,
    /// The virtual at + 0x5c answers (a waypoint) and the one at + 0x68 (a store).
    pub is_waypoint: bool,
    pub is_store: bool,
    /// The creature behind the object (the virtual at + 0x30): its + 0x11ac is not 0 (a party
    /// member the party shares things with). None when the object is not a creature.
    pub creature_shared_11ac: Option<bool>,
}

/// What reads of the viewer (the player's game object).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VisViewer {
    pub id: u32,
    /// + 0x94.
    pub position: [f32; 3],
    /// CSWSObject::GetArea is not 0.
    pub in_area: bool,
    /// The viewer as a creature: its + 0x354 (the place it is going to) and its spot and
    /// listen distances. None when the virtual at + 0x30 answers 0.
    pub creature: Option<ViewerCreature>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewerCreature {
    pub transit_position: [f32; 3],
    pub spot: f64,
    pub listen: f64,
}

/// A trigger is visible whenever the generic range rule says so: the game goes on to read its
/// trap and the viewer's reputation, but every branch ends in "visible".
pub fn visible(object: &VisObject, viewer: &VisViewer, invisible: impl FnOnce() -> bool, list_flags: impl FnOnce() -> Option<u8>) -> bool {
    let mut at = viewer.position;
    let mut in_area = true;
    if !viewer.in_area && let Some(c) = &viewer.creature {
        in_area = false;
        at = c.transit_position;
    }
    let d2 = distance_squared(object.position, at);
    let r = range(viewer.creature.map(|c| (c.spot, c.listen)));
    let r2 = range_squared(r);
    let in_range = r2 >= d2;
    if object.kind == TYPE_WAYPOINT || object.is_waypoint || object.kind == TYPE_STORE || object.is_store {
        return false;
    }
    if object.kind == TYPE_CREATURE {
        if viewer.creature.is_none() {
            return false;
        }
        if object.id == viewer.id || object.creature_shared_11ac == Some(true) {
            return true;
        }
        if !in_area {
            return (in_range || object.always) && !invisible();
        }
        return list_flags().is_some_and(|f| f & 1 != 0 || (f >> 1) & 1 != 0);
    }
    in_range || object.always
}

/// What the sort reads of the viewer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SortViewer {
    pub position: [f32; 3],
    /// CSWSObject::GetArea is not 0.
    pub in_area: bool,
    pub creature: Option<ViewerCreature>,
    /// CServerExoApp::GetModule is not 0 (asked only for a creature with no area).
    pub module: bool,
}

/// Which area's objects the sort walks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortArea {
    /// No area at all: the sort lists nothing.
    None,
    /// The viewer's own area, distances from its position.
    Own,
    /// The module's area (the viewer is between areas), distances from the place it is going
    /// to (its creature's + 0x354).
    Module,
}

pub fn sort_area(v: &SortViewer) -> (SortArea, [f32; 3]) {
    if v.in_area {
        return (SortArea::Own, v.position);
    }
    match &v.creature {
        Some(c) if v.module => (SortArea::Module, c.transit_position),
        _ => (SortArea::None, v.position),
    }
}

/// What asks of an object (its virtual casts, in the order it asks them).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CategoryProbe {
    pub id: u32,
    /// The creature behind it (+ 0x30): its + 0x520.
    pub creature_520: Option<u32>,
    /// The casts at + 0x18 (a door), + 0x48 (a placeable, with its + 0x3f0), + 0x38, + 0x50 and
    /// + 0x40 (a trigger) answered something.
    pub as_18: bool,
    pub as_48: Option<u32>,
    pub as_38: bool,
    pub as_50: bool,
    pub as_40: bool,
}

/// : the group an object is sent in. 0 the viewer's
/// own creature, 1 a creature whose + 0x520 is 1, 4 any other creature, 6 / 8 / 7 / 9 / 5 by
/// the first cast that answers (a placeable only while its + 0x3f0 is 0), 0xff none.
pub fn category(o: &CategoryProbe, viewer_id: u32) -> u32 {
    if let Some(c520) = o.creature_520 {
        return if viewer_id == o.id {
            0
        } else if c520 == 1 {
            1
        } else {
            4
        };
    }
    if o.as_18 {
        return 6;
    }
    if let Some(p) = o.as_48 {
        return if p == 0 { 8 } else { NO_CATEGORY };
    }
    if o.as_38 {
        return 7;
    }
    if o.as_50 {
        return 9;
    }
    if o.as_40 {
        return 5;
    }
    NO_CATEGORY
}

/// One object of the area, as the sort's walk finds it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Candidate {
    pub id: u32,
    /// CGameObjectArray::GetGameObject succeeded and gave an object.
    pub found: bool,
    /// The type byte at + 8.
    pub kind: u8,
    /// + 0x94.
    pub position: [f32; 3],
    /// The cast at + 0x10 (AsSWSObject): None when it answers 0, else its + 0x260 is not 0.
    pub always: Option<bool>,
    pub probe: CategoryProbe,
}

/// One entry of the sorted array: 12 bytes, id, distance (`f32`), category.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub id: ServerId,
    pub distance: f32,
    pub category: u32,
}

/// : the objects of the viewer's area
/// (or the module's, between areas) the update will visit, nearest first within a category
/// categories in ascending order. An object is listed when its type byte is above 4 and it is
/// in range (strictly: squared range above the squared distance), or always sent, or the player
/// already has a last-update object for the VIEWER's id (`has_viewer_luo`: the game asks for
/// the viewer's id, not the object's, so once the player's own object has been sent every
/// object in the area is listed), and its category is not 0xff. `candidates` are the area's
/// objects in the order GetFirstObjectInArea / GetNextObjectInArea give them. Stable: an equal
/// category and distance goes after the ones already listed.
pub fn sort_for_update(viewer: &SortViewer, viewer_id: u32, mut has_viewer_luo: impl FnMut() -> bool, candidates: &[Candidate]) -> Vec<Entry> {
    let (area, at) = sort_area(viewer);
    let mut out: Vec<Entry> = Vec::new();
    if area == SortArea::None {
        return out;
    }
    let r = range(viewer.creature.map(|c| (c.spot, c.listen)));
    let r2 = range_squared(r);
    for c in candidates {
        if !c.found || c.kind <= SORT_MIN_TYPE {
            continue;
        }
        let d2 = distance_squared(c.position, at);
        let always = c.always.unwrap_or(false);
        let mut listed = r2 > d2 || always;
        if !listed && has_viewer_luo() {
            listed = true;
        }
        let cat = category(&c.probe, viewer_id);
        if !listed || cat == NO_CATEGORY {
            continue;
        }
        let mut i = out.len();
        while i > 0 {
            let e = &out[i - 1];
            let before = cat < e.category
                || (cat == e.category && {
                    let ed = f64::from(e.distance);
                    d2 < (ed * ed) as f32
                });
            if !before {
                break;
            }
            i -= 1;
        }
        out.insert(i, Entry { id: ServerId(c.id), distance: (f64::from(d2).sqrt()) as f32, category: cat });
    }
    out
}

/// The sorted entries one stage of visits: those of the given
/// category, in order.
pub fn stage_entries(sorted: &[Entry], category: u32) -> impl Iterator<Item = &Entry> {
    sorted.iter().filter(move |e| e.category == category)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn creature(id: u32) -> CategoryProbe {
        CategoryProbe { id, creature_520: Some(0), ..Default::default() }
    }

    #[test]
    fn the_range_takes_the_larger_distance() {
        assert_eq!(range(None), 250.0);
        assert_eq!(range(Some((30.0, 20.0))), 30.0);
        assert_eq!(range(Some((20.0, 30.0))), 30.0);
        assert_eq!(range(Some((20.0, 20.0))), 20.0);
        assert_eq!(range(Some((f64::NAN, 20.0))), 20.0);
        assert!(range(Some((20.0, f64::NAN))).is_nan());
    }

    #[test]
    fn the_distance_ignores_height() {
        assert_eq!(distance_squared([3.0, 4.0, 100.0], [0.0, 0.0, -5.0]), 25.0);
    }

    #[test]
    fn visibility_is_inclusive_and_the_sort_strict() {
        let viewer = VisViewer { id: 1, in_area: true, ..Default::default() };
        let at_edge = VisObject { id: 2, kind: 9, position: [250.0, 0.0, 0.0], ..Default::default() };
        assert!(visible(&at_edge, &viewer, || false, || None));
        let sv = SortViewer { in_area: true, ..Default::default() };
        let c = Candidate { id: 2, found: true, kind: 9, position: [250.0, 0.0, 0.0], always: Some(false), probe: CategoryProbe { id: 2, as_48: Some(0), ..Default::default() } };
        assert!(sort_for_update(&sv, 1, || false, &[c]).is_empty());
        let near = Candidate { position: [249.0, 0.0, 0.0], ..c };
        assert_eq!(sort_for_update(&sv, 1, || false, &[near]).len(), 1);
        // The player's own LUO lists everything.
        assert_eq!(sort_for_update(&sv, 1, || true, &[c]).len(), 1);
    }

    #[test]
    fn creatures_follow_the_visible_list_between_areas_and_range_inside() {
        let c = |spot| ViewerCreature { transit_position: [0.0; 3], spot, listen: 10.0 };
        let o = VisObject { id: 2, kind: 5, position: [20.0, 0.0, 0.0], creature_shared_11ac: Some(false), ..Default::default() };
        let inside = VisViewer { id: 1, in_area: true, creature: Some(c(40.0)), ..Default::default() };
        // With an area the visible list decides, not the range.
        assert!(!visible(&o, &inside, || panic!("not asked"), || None));
        assert!(visible(&o, &inside, || panic!("not asked"), || Some(2)));
        assert!(!visible(&o, &inside, || panic!("not asked"), || Some(0x10)));
        let moving = VisViewer { in_area: false, ..inside };
        assert!(visible(&o, &moving, || false, || panic!("not asked")));
        assert!(!visible(&o, &moving, || true, || panic!("not asked")));
        let far = VisObject { position: [200.0, 0.0, 0.0], ..o };
        assert!(!visible(&far, &moving, || false, || panic!("not asked")));
        assert!(visible(&VisObject { always: true, ..far }, &moving, || false, || panic!("not asked")));
        // A viewer that is not a creature never sees one, a party member always.
        assert!(!visible(&o, &VisViewer { creature: None, ..inside }, || false, || Some(1)));
        assert!(visible(&VisObject { creature_shared_11ac: Some(true), ..far }, &inside, || true, || None));
        assert!(visible(&VisObject { id: 1, ..far }, &inside, || true, || None));
    }

    #[test]
    fn waypoints_and_stores_are_never_sent() {
        let viewer = VisViewer { id: 1, in_area: true, ..Default::default() };
        let o = VisObject { id: 2, kind: TYPE_WAYPOINT, always: true, ..Default::default() };
        assert!(!visible(&o, &viewer, || false, || None));
        assert!(!visible(&VisObject { kind: 9, is_store: true, ..o }, &viewer, || false, || None));
    }

    #[test]
    fn the_sort_orders_by_category_then_distance_and_keeps_ties_in_walk_order() {
        let sv = SortViewer { in_area: true, ..Default::default() };
        let mk = |id, x, probe: CategoryProbe| Candidate { id, found: true, kind: 5, position: [x, 0.0, 0.0], always: Some(false), probe };
        let p = |id| CategoryProbe { id, as_48: Some(0), ..Default::default() };
        let list = [mk(10, 30.0, p(10)), mk(11, 5.0, creature(11)), mk(12, 20.0, p(12)), mk(13, 20.0, p(13)), mk(14, 1.0, creature(14))];
        let ids: Vec<u32> = sort_for_update(&sv, 1, || false, &list).iter().map(|e| e.id.0).collect();
        assert_eq!(ids, [14, 11, 12, 13, 10]);
        // An object of type 4 or below, one not found and one with no category are skipped.
        let mut skipped = list;
        skipped[0].kind = 4;
        skipped[1].found = false;
        skipped[2].probe = CategoryProbe { id: 12, ..Default::default() };
        let ids: Vec<u32> = sort_for_update(&sv, 1, || false, &skipped).iter().map(|e| e.id.0).collect();
        assert_eq!(ids, [14, 13]);
    }

    #[test]
    fn the_categories() {
        let c = |c520| CategoryProbe { id: 7, creature_520: Some(c520), ..Default::default() };
        assert_eq!(category(&c(0), 7), 0);
        assert_eq!(category(&c(1), 8), 1);
        assert_eq!(category(&c(0), 8), 4);
        let o = CategoryProbe { id: 7, ..Default::default() };
        assert_eq!(category(&CategoryProbe { as_18: true, as_48: Some(1), ..o }, 8), 6);
        assert_eq!(category(&CategoryProbe { as_48: Some(0), ..o }, 8), 8);
        assert_eq!(category(&CategoryProbe { as_48: Some(1), as_38: true, ..o }, 8), NO_CATEGORY);
        assert_eq!(category(&CategoryProbe { as_38: true, as_50: true, ..o }, 8), 7);
        assert_eq!(category(&CategoryProbe { as_50: true, as_40: true, ..o }, 8), 9);
        assert_eq!(category(&CategoryProbe { as_40: true, ..o }, 8), 5);
        assert_eq!(category(&o, 8), NO_CATEGORY);
    }

    #[test]
    fn a_viewer_between_areas_measures_from_where_it_is_going() {
        let c = ViewerCreature { transit_position: [9.0, 9.0, 9.0], spot: 5.0, listen: 5.0 };
        let v = SortViewer { position: [1.0, 1.0, 1.0], in_area: false, creature: Some(c), module: true };
        assert_eq!(sort_area(&v), (SortArea::Module, [9.0, 9.0, 9.0]));
        assert_eq!(sort_area(&SortViewer { module: false, ..v }).0, SortArea::None);
        assert_eq!(sort_area(&SortViewer { creature: None, ..v }).0, SortArea::None);
        assert_eq!(sort_area(&SortViewer { in_area: true, ..v }), (SortArea::Own, [1.0, 1.0, 1.0]));
    }
}
