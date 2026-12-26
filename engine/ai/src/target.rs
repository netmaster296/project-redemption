use crate::{Answer, INVALID};

/// What the object array holds at an id the area's list names ( and the casts the
/// search makes on it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Listed<C> {
    /// Its AsSWSObject's position; None when the cast is null.
    pub object: Option<[f32; 3]>,
    /// Its AsSWSCreature.
    pub creature: Option<C>,
}

/// What the search reads, in the game's terms.
pub trait Targets {
    type Creature: Copy;

    fn creature_id(&self, c: Self::Creature) -> u32;
    fn position(&self, c: Self::Creature) -> [f32; 3];
    /// CServerExoApp::GetCreatureByGameObjectID.
    fn creature_by_id(&self, id: u32) -> Answer<Option<Self::Creature>>;
    fn area_list(&self, c: Self::Creature) -> Answer<Option<Vec<u32>>>;
    /// : None for no object.
    fn listed(&self, id: u32) -> Answer<Option<Listed<Self::Creature>>>;
    /// CSWSObject::GetReputation(toward, 0) on the AsSWSObject of the object `of` names; None
    /// when there is no such object (or its cast is null).
    fn reputation(&self, of: u32, toward: u32) -> Answer<Option<i32>>;
    /// The virtual GetIsDead.
    fn dead(&self, c: Self::Creature) -> Answer<bool>;
    fn party_member(&self, c: Self::Creature) -> Answer<bool>;
    /// The virtual GetCurrentHitPoints(0).
    fn current_hit_points(&self, c: Self::Creature) -> Answer<i16>;
    /// GetVisibleListElement(id) exists and has bit 0 (seen).
    fn seen(&self, c: Self::Creature, id: u32) -> Answer<bool>;
    /// The CPathfindInformation's personal space (+8, CREPERSPACE).
    fn personal_space(&self, c: Self::Creature) -> Answer<f32>;
    /// Upper bound on candidate `personal_space` in this area, used to pad X-axis pruning so
    /// large bosses/droids are never pruned before true edge-to-edge distance is evaluated.
    fn max_target_personal_space(&self) -> f32 {
        5.0
    }
    /// CSWSArea::ClearLineOfSight(from, to, &hit, &hit object, c's id, target, 1, 0) in c's
    /// area returns non-zero.
    fn line_of_sight(&self, c: Self::Creature, from: [f32; 3], to: [f32; 3], target: u32) -> Answer<bool>;

    /// CSWSObject::GetAIStateReputation(id) on the object `holder` names: how the object `id`
    /// names regards the holder.
    fn ai_state_reputation(&self, holder: u32, id: u32) -> Answer<u8> {
        Ok(ai_state(self.reputation(id, holder)?))
    }
}

/// GetAIStateReputation's bands over a reputation (50 when the object isn't there): 1 a
/// friend (90 and up), 2 an enemy (10 and below), 0 otherwise.
pub fn ai_state(reputation: Option<i32>) -> u8 {
    let r = reputation.unwrap_or(0x32);
    if r >= 0x5a {
        1
    } else if r <= 0xa {
        2
    } else {
        0
    }
}

/// Vector::operator-: each component's difference stored as a float.
fn difference(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| (a[i] as f64 - b[i] as f64) as f32)
}

/// vector_magnitude: z² + (y² + x²) at double precision stored as a float, then its
/// square root stored as a float.
fn magnitude(v: [f32; 3]) -> f32 {
    let [x, y, z] = v.map(|c| c as f64);
    let squares = (z * z + (y * y + x * x)) as f32;
    (squares as f64).sqrt() as f32
}

/// 1.5 m above a point:.
fn raised(p: [f32; 3]) -> [f32; 3] {
    [p[0], p[1], (p[2] as f64 + 1.5) as f32]
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Right,
}

struct Search<'w, W: Targets + ?Sized> {
    w: &'w W,
    c: W::Creature,
    own: u32,
    me: [f32; 3],
    exclude: u32,
    previous: u32,
    /// Padding (`self_space + max_target_personal_space`) added to X-pruning so large bosses
    /// whose center is further than `best` but whose edge is closer are not skipped.
    prune_pad: f64,
    /// The origin, worked out the first time a candidate gets that far.
    origin: Option<[f32; 3]>,
    best: f32,
    answer: u32,
}

impl<W: Targets + ?Sized> Search<'_, W> {
    /// The searcher's position, or `previous`'s when one is given ((0, 0, 0) when it names no
    /// creature: the game's zeroed locals).
    fn origin(&mut self) -> Answer<[f32; 3]> {
        if let Some(o) = self.origin {
            return Ok(o);
        }
        let o = if self.previous == INVALID {
            self.me
        } else {
            match self.w.creature_by_id(self.previous)? {
                Some(p) => self.w.position(p),
                None => [0.0; 3],
            }
        };
        self.origin = Some(o);
        Ok(o)
    }

    /// One object of the list; true when the walk on its side stops here.
    fn consider(&mut self, id: u32, side: Side) -> Answer<bool> {
        let w = self.w;
        let Some(listed) = w.listed(id)? else { return Ok(false) };
        if id == self.own || id == self.exclude {
            return Ok(false);
        }
        let hostile = if self.previous == INVALID {
            w.ai_state_reputation(self.own, id)? == 2
        } else {
            match listed.creature {
                Some(_) => w.ai_state_reputation(id, self.previous)? == 2,
                None => false,
            }
        };
        if let Some(candidate) = listed.creature
            && hostile
            && !w.dead(candidate)?
        {
            let down = w.party_member(candidate)? && w.current_hit_points(candidate)? < 1;
            if !down && w.seen(self.c, id)? {
                let origin = self.origin()?;
                let at = w.position(candidate);
                let mut d = magnitude(difference(origin, at));
                d -= w.personal_space(self.c)?;
                d -= w.personal_space(candidate)?;
                if d < self.best {
                    // Always test LOS consistently from the searcher's own position to the candidate.
                    let from = raised(self.me);
                    if w.line_of_sight(self.c, from, raised(at), id)? {
                        self.best = d;
                        self.answer = id;
                    }
                }
            }
        }
        // Stop once no candidate further along x (accounting for personal_space radii) can be nearer.
        Ok(match listed.object {
            Some(p) => {
                let gap = if side == Side::Left { self.me[0] as f64 - p[0] as f64 } else { p[0] as f64 - self.me[0] as f64 };
                (self.best as f64 + self.prune_pad) < gap
            }
            None => false,
        })
    }
}

/// on the creature `c`: the nearest creature (by distance less the two personal
/// spaces, from `c` or from `previous`) within `range` that is hostile - to `c` with
/// `previous` OBJECT_INVALID, else to `previous` - alive, seen by `c` and in a clear line
/// never `c` itself or `exclude`. OBJECT_INVALID for none.
pub fn find_new_target<W: Targets + ?Sized>(w: &W, c: W::Creature, range: f32, exclude: u32, previous: u32) -> Answer<u32> {
    let Some(list) = w.area_list(c)? else { return Ok(INVALID) };
    let own = w.creature_id(c);
    let Some(index) = list.iter().position(|&id| id == own) else { return Ok(INVALID) };
    let self_space = w.personal_space(c).unwrap_or(0.0).max(0.0) as f64;
    let prune_pad = self_space + w.max_target_personal_space().max(0.0) as f64;
    let mut s = Search { w, c, own, me: w.position(c), exclude, previous, prune_pad, origin: None, best: range, answer: INVALID };
    let (i, count) = (index as isize, list.len() as isize);
    let (mut left, mut right) = (true, true);
    let mut k = 0isize;
    while i - k >= 0 || i + k < count {
        // A walk ends past its end of the list, or where an object stops it.
        if left && (i - k < 0 || s.consider(list[(i - k) as usize], Side::Left)?) {
            left = false;
        }
        if right && (i + k >= count || s.consider(list[(i + k) as usize], Side::Right)?) {
            right = false;
        }
        k += 1;
    }
    Ok(s.answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};

    #[derive(Clone)]
    struct Thing {
        at: [f32; 3],
        creature: bool,
        server_object: bool,
        space: f32,
        hp: i16,
        dead: bool,
        party: bool,
    }

    fn creature(x: f32, y: f32) -> Thing {
        Thing { at: [x, y, 0.0], creature: true, server_object: true, space: 0.5, hp: 10, dead: false, party: false }
    }

    /// An area of objects sorted by x, the searcher 1: everyone else hostile to it, seen and in
    /// sight unless a test says otherwise.
    struct Area {
        things: HashMap<u32, Thing>,
        list: Vec<u32>,
        reputations: HashMap<(u32, u32), i32>,
        unseen: HashSet<u32>,
        blocked: HashSet<u32>,
        lines: RefCell<Vec<([f32; 3], u32)>>,
        asked: RefCell<Vec<u32>>,
    }

    impl Area {
        fn new(things: Vec<(u32, Thing)>) -> Area {
            let mut list: Vec<(u32, f32)> = things.iter().map(|(id, t)| (*id, t.at[0])).collect();
            list.sort_by(|a, b| a.1.total_cmp(&b.1));
            Area { list: list.into_iter().map(|(id, _)| id).collect(), things: things.into_iter().collect(), reputations: HashMap::new(), unseen: HashSet::new(), blocked: HashSet::new(), lines: RefCell::new(Vec::new()), asked: RefCell::new(Vec::new()) }
        }
    }

    impl Targets for Area {
        type Creature = u32;
        fn creature_id(&self, c: u32) -> u32 {
            c
        }
        fn position(&self, c: u32) -> [f32; 3] {
            self.things[&c].at
        }
        fn creature_by_id(&self, id: u32) -> Answer<Option<u32>> {
            Ok(self.things.get(&id).filter(|t| t.creature).map(|_| id))
        }
        fn area_list(&self, _c: u32) -> Answer<Option<Vec<u32>>> {
            Ok(Some(self.list.clone()))
        }
        fn listed(&self, id: u32) -> Answer<Option<Listed<u32>>> {
            self.asked.borrow_mut().push(id);
            Ok(self.things.get(&id).map(|t| Listed { object: t.server_object.then_some(t.at), creature: t.creature.then_some(id) }))
        }
        /// Everyone hates everyone unless set.
        fn reputation(&self, of: u32, toward: u32) -> Answer<Option<i32>> {
            Ok(self.things.get(&of).map(|_| self.reputations.get(&(of, toward)).copied().unwrap_or(0)))
        }
        fn dead(&self, c: u32) -> Answer<bool> {
            Ok(self.things[&c].dead)
        }
        fn party_member(&self, c: u32) -> Answer<bool> {
            Ok(self.things[&c].party)
        }
        fn current_hit_points(&self, c: u32) -> Answer<i16> {
            Ok(self.things[&c].hp)
        }
        fn seen(&self, _c: u32, id: u32) -> Answer<bool> {
            Ok(!self.unseen.contains(&id))
        }
        fn personal_space(&self, c: u32) -> Answer<f32> {
            Ok(self.things[&c].space)
        }
        fn line_of_sight(&self, _c: u32, from: [f32; 3], _to: [f32; 3], target: u32) -> Answer<bool> {
            self.lines.borrow_mut().push((from, target));
            Ok(!self.blocked.contains(&target))
        }
    }

    #[test]
    fn the_bands() {
        assert_eq!(ai_state(None), 0);
        assert_eq!(ai_state(Some(10)), 2);
        assert_eq!(ai_state(Some(11)), 0);
        assert_eq!(ai_state(Some(89)), 0);
        assert_eq!(ai_state(Some(90)), 1);
        assert_eq!(ai_state(Some(-5)), 2);
    }

    #[test]
    fn the_nearest_hostile_seen_creature_in_sight() {
        let mut a = Area::new(vec![(1, creature(0.0, 0.0)), (2, creature(3.0, 0.0)), (3, creature(-2.0, 0.0)), (4, creature(1.0, 5.0))]);
        assert_eq!(find_new_target(&a, 1, 30.0, INVALID, INVALID), Ok(3));
        a.unseen.insert(3);
        assert_eq!(find_new_target(&a, 1, 30.0, INVALID, INVALID), Ok(2));
        a.blocked.insert(2);
        assert_eq!(find_new_target(&a, 1, 30.0, INVALID, INVALID), Ok(4));
        // Friends, neutrals, the dead, a party member down, the excluded: none.
        a.reputations.insert((4, 1), 50);
        assert_eq!(find_new_target(&a, 1, 30.0, INVALID, INVALID), Ok(INVALID));
        a.reputations.insert((4, 1), 10);
        a.things.get_mut(&4).unwrap().dead = true;
        assert_eq!(find_new_target(&a, 1, 30.0, INVALID, INVALID), Ok(INVALID));
        let t = a.things.get_mut(&4).unwrap();
        t.dead = false;
        t.party = true;
        t.hp = 0;
        assert_eq!(find_new_target(&a, 1, 30.0, INVALID, INVALID), Ok(INVALID));
        a.things.get_mut(&4).unwrap().hp = 1;
        assert_eq!(find_new_target(&a, 1, 30.0, INVALID, INVALID), Ok(4));
        assert_eq!(find_new_target(&a, 1, 30.0, 4, INVALID), Ok(INVALID));
    }

    #[test]
    fn the_range_counts_without_the_personal_spaces_and_is_strict() {
        let a = Area::new(vec![(1, creature(0.0, 0.0)), (2, creature(3.0, 0.0))]);
        // 3 - 0.5 - 0.5 = 2.
        assert_eq!(find_new_target(&a, 1, 2.0, INVALID, INVALID), Ok(INVALID));
        assert_eq!(find_new_target(&a, 1, 2.0001, INVALID, INVALID), Ok(2));
    }

    #[test]
    fn no_area_or_not_in_its_list_is_none() {
        let mut a = Area::new(vec![(1, creature(0.0, 0.0)), (2, creature(1.0, 0.0))]);
        a.list.retain(|&id| id != 1);
        assert_eq!(find_new_target(&a, 1, 30.0, INVALID, INVALID), Ok(INVALID));
    }

    #[test]
    fn previous_takes_its_position_and_its_enemies() {
        // 5 is far from the searcher but next to the previous target 9, which hates it and not
        // 2 or itself.
        let mut a = Area::new(vec![(1, creature(0.0, 0.0)), (2, creature(-1.0, 0.0)), (9, creature(10.0, 0.0)), (5, creature(11.0, 0.0))]);
        a.reputations.insert((9, 2), 50);
        a.reputations.insert((9, 9), 50);
        // The walks stop by the searcher's x: past 9 (10 m along x) a range of 3 never gets to 5.
        assert_eq!(find_new_target(&a, 1, 3.0, INVALID, 9), Ok(INVALID));
        assert_eq!(find_new_target(&a, 1, 12.0, INVALID, 9), Ok(5));
        // Both left and right walks test LOS consistently from the searcher's own eyes.
        assert_eq!(a.lines.borrow().last(), Some(&([0.0, 0.0, 1.5], 5)));
    }

    #[test]
    fn the_left_walk_draws_from_the_searcher() {
        let mut a = Area::new(vec![(1, creature(0.0, 0.0)), (5, creature(-11.0, 0.0)), (9, creature(-10.0, 0.0))]);
        a.reputations.insert((9, 9), 50);
        assert_eq!(find_new_target(&a, 1, 12.0, INVALID, 9), Ok(5));
        assert_eq!(a.lines.borrow().last(), Some(&([0.0, 0.0, 1.5], 5)));
    }

    #[test]
    fn a_previous_that_names_no_creature_measures_from_the_origin() {
        // 77 is a placeable outside the list: its faction answers the reputation, but
        // GetCreatureByGameObjectID finds no creature, so distances run from (0, 0, 0).
        let mut a = Area::new(vec![(1, creature(5.0, 0.0)), (2, creature(1.0, 0.0)), (3, creature(8.0, 0.0))]);
        let mut place = creature(100.0, 0.0);
        place.creature = false;
        a.things.insert(77, place);
        assert_eq!(find_new_target(&a, 1, 5.0, INVALID, 77), Ok(2));
        // Without the quirk (from the searcher) 3 would be nearer.
        assert_eq!(find_new_target(&a, 1, 5.0, INVALID, INVALID), Ok(3));
        // A previous that names nothing: nobody is hostile to it.
        assert_eq!(find_new_target(&a, 1, 5.0, INVALID, 78), Ok(INVALID));
    }

    #[test]
    fn the_walks_stop_past_the_padded_best_distance_along_x() {
        // Target 2 at edge distance ~1.0m; with self_space(0.5) + max_target(5.0) = 5.5m pad,
        // prune threshold is ~6.5m. A placeable at x=7.0 stops the right walk before 3 at x=8.5.
        let mut place = creature(7.0, 0.0);
        place.creature = false;
        let a = Area::new(vec![(1, creature(0.0, 0.0)), (2, creature(0.1, 2.0)), (7, place.clone()), (3, creature(8.5, 0.0))]);
        assert_eq!(find_new_target(&a, 1, 30.0, INVALID, INVALID), Ok(2));
        assert!(a.asked.borrow().contains(&7) && !a.asked.borrow().contains(&3), "asked {:?}", a.asked.borrow());
        // An object without AsSWSObject never stops a walk.
        place.server_object = false;
        let a = Area::new(vec![(1, creature(0.0, 0.0)), (2, creature(0.1, 2.0)), (7, place), (3, creature(8.5, 0.0))]);
        assert_eq!(find_new_target(&a, 1, 30.0, INVALID, INVALID), Ok(2));
        assert!(a.asked.borrow().contains(&3));
    }

    #[test]
    fn the_walks_alternate_left_then_right_by_index() {
        let a = Area::new(vec![(1, creature(0.0, 0.0)), (2, creature(-1.0, 0.0)), (3, creature(1.0, 0.0)), (4, creature(-8.0, 0.0)), (5, creature(8.0, 0.0)), (6, creature(-10.0, 0.0)), (7, creature(10.0, 0.0))]);
        assert_eq!(find_new_target(&a, 1, 0.5, INVALID, INVALID), Ok(2));
        // Visits searcher twice, 2 and 3, then 4 and 5 past best(0) + pad(5.5), stopping before 6 and 7.
        assert_eq!(*a.asked.borrow(), vec![1, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn the_distance_is_stored_as_floats_each_step() {
        // vector_magnitude rounds the sum of the squares to a float before the root.
        let v = [1.0e-3, 3.0, 7.0];
        let exact = (v[0] as f64 * v[0] as f64 + v[1] as f64 * v[1] as f64 + v[2] as f64 * v[2] as f64).sqrt() as f32;
        let m = magnitude(v);
        assert!((m - exact).abs() <= f32::EPSILON * 8.0);
        assert_eq!(magnitude([3.0, 4.0, 0.0]), 5.0);
        assert_eq!(raised([0.0, 0.0, 0.1]), [0.0, 0.0, (0.1f32 as f64 + 1.5) as f32]);
    }

    #[test]
    fn large_boss_past_intermediate_object_is_not_pruned_by_x_gap() {
        // Searcher at x=0 (space 0.5) with range 3.0; a crate at x=3.5; a large boss at x=5.0
        // with personal_space=4.0 (true edge distance 5.0 - 0.5 - 4.0 = 0.5m!).
        let mut crate_obj = creature(3.5, 0.0);
        crate_obj.creature = false;
        let mut boss = creature(5.0, 0.0);
        boss.space = 4.0;
        let a = Area::new(vec![(1, creature(0.0, 0.0)), (7, crate_obj), (9, boss)]);
        assert_eq!(find_new_target(&a, 1, 3.0, INVALID, INVALID), Ok(9));
    }
}
