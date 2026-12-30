use std::rc::Rc;

use tsl_formats::bwm::Vec3;

use super::field::*;
use super::points::slot;
use super::{Block, Effect, Outcome, PathWorld, Planner, ftol};
use crate::geometry::{add, dot, length, normalize, r, scale, sub, w};
use crate::mesh::{Bad, Checked};

/// The transposition table (`super::TABLE_ENTRIES` of 16 bytes): two ways of 256.
const WAY: i32 = 0x100;
/// An empty grid-table entry's cost.
const EMPTY_COST: u32 = 0x8000_0000;
/// The grid's step is the creature's radius, at least this.
const MIN_STEP: f32 = 0.1;
/// The search may run this many grid units beyond the start's distance.
const EXTRA: i32 = 0x24;
/// Points a round may expand before it aborts.
const MAX_NODES: u32 = 0x40;
/// while searching and after.
const LIMIT_SEARCHING: f32 = 10.0;
const LIMIT_IDLE: f32 = 700.0;
/// Ends this close (squared) to the last request's resume its search.
const SAME_ENDS: f64 = 9.999999747378752e-05;
/// The goal shortcut aims this many step tolerances back from the goal.
const SHORTCUT: f64 = 1.2000000476837158;
const HALF: f32 = 0.5;
const QUARTER: f32 = 0.25;
const SEARCH_END: f64 = 0.004999999888241291;

/// A grid table entry's first word, or Bad for a slot before the table.
fn entry(slot: i32) -> Checked<usize> {
    usize::try_from(slot).map(|s| s * 4).map_err(|_| Bad)
}

/// The CRT's abs.
fn abs(x: i32) -> i32 {
    x.wrapping_abs()
}

/// A grid successor: its cost and grid coordinates.
#[derive(Clone, Copy, Debug)]
pub(super) struct Link {
    cost: i32,
    x: i32,
    y: i32,
    z: i32,
}

enum GridLinks {
    One(Link),
    Many(Rc<[Link]>),
}

impl GridLinks {
    #[inline]
    fn as_slice(&self) -> &[Link] {
        match self {
            GridLinks::One(l) => std::slice::from_ref(l),
            GridLinks::Many(v) => v,
        }
    }
}

impl<W: PathWorld> Planner<'_, W> {
    /// : the grid table (allocated if the area has none), cleared. Bad when the
    /// area's isn't a table-sized block.
    fn clear_grid_table(&mut self) -> Checked<()> {
        self.area.grid_table = Some(Block::cleared_table(self.area.grid_table.take(), EMPTY_COST)?);
        Ok(())
    }

    /// : the cost and bound stored for grid point (x, y).
    fn grid_lookup(&self, x: i32, y: i32) -> Checked<Option<(i32, i32)>> {
        let table = self.area.grid_table.as_ref().ok_or(Bad)?;
        let s = slot(x, y);
        for way in [s, s + WAY] {
            let e = entry(way)?;
            if table.u(e)? as i32 == x && table.u(e + 1)? as i32 == y {
                return Ok(Some((table.u(e + 2)? as i32, table.u(e + 3)? as i32)));
            }
        }
        Ok(None)
    }

    /// CSWSArea::GridDFSTransTablePut: into the first way unless it holds another
    /// point at a cost no higher (and, at the same cost, a bound no higher).
    fn grid_store(&mut self, x: i32, y: i32, cost: i32, bound: i32) -> Checked<()> {
        let table = self.area.grid_table.as_mut().ok_or(Bad)?;
        let mut s = slot(x, y);
        let e = entry(s)?;
        let other = table.u(e)? as i32 != x || table.u(e + 1)? as i32 != y;
        let held = table.u(e + 2)? as i32;
        if other && held <= cost && (held != cost || table.u(e + 3)? as i32 <= bound) {
            s += WAY;
        }
        let e = entry(s)?;
        for (k, v) in [x, y, cost, bound].into_iter().enumerate() {
            table.set(e + k, v as u32)?;
        }
        Ok(())
    }

    /// A grid point in the world: ((origin + i across) + j along) + k up, as the engine sums
    /// it.
    fn grid_point(&self, i: f32, j: f32, k: f32) -> Vec3 {
        let p = add(self.info.v(GRID_FRAME + 0xc), scale(self.info.v(GRID_FRAME + 0x18), i));
        let p = add(p, scale(self.info.v(GRID_FRAME + 0x24), j));
        add(p, scale(self.info.v(GRID_FRAME + 0x30), k))
    }

    /// The same without the up term.
    fn grid_point_flat(&self, i: f32, j: f32) -> Vec3 {
        let p = add(self.info.v(GRID_FRAME + 0xc), scale(self.info.v(GRID_FRAME + 0x18), i));
        add(p, scale(self.info.v(GRID_FRAME + 0x24), j))
    }

    /// : the successors of grid point (x, y, z) at `cost` with `bound` left, each
    /// a direct line away. At bound 4, and every sixth cost (4, 10,...) beyond, the goal is
    /// tried first: straight (step tolerance 1 or less), or a point the step tolerance back
    /// from it towards here when that is no nearer than here; then the furthest point towards
    /// it a binary search reaches. Any of these is the only successor. Otherwise the eight
    /// neighbours, sorted by their distance to the goal (an insertion sort that moves equals).
    fn grid_links(&mut self, cost: i32, bound: i32, x: i32, y: i32, z: i32) -> Checked<GridLinks> {
        let radius = self.info.f(RADIUS);
        let height = self.info.f(HEIGHT);
        let is_start = cost == 0;
        let cache_key = (is_start, x, y, z);
        let here: Vec3 = if is_start { [self.info.f(START), self.info.f(START + 4), 0.0] } else { self.grid_point(x as f32, y as f32, z as f32) };
        if bound == 4 || (bound > 4 && cost % 6 == 4) {
            if !self.no_link_cache
                && let Some(&cached) = self.grid_shortcut_cache.get(&cache_key)
            {
                if let Some(link) = cached {
                    return Ok(GridLinks::One(link));
                }
            } else {
                let shortcut = self.compute_grid_shortcut(here, radius, height, x, y, z)?;
                if !self.no_link_cache {
                    self.grid_shortcut_cache.insert(cache_key, shortcut);
                }
                if let Some(link) = shortcut {
                    return Ok(GridLinks::One(link));
                }
            }
        }
        if !self.no_link_cache
            && let Some(cached) = self.grid_neighbor_cache.get(&cache_key)
        {
            return Ok(GridLinks::Many(Rc::clone(cached)));
        }
        let mut links: Vec<Link> = Vec::with_capacity(8);
        for dy in -1..=1i32 {
            for dx in -1..=1i32 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let (nx, ny) = (x.wrapping_add(dx), y.wrapping_add(dy));
                let target = self.grid_point(nx as f32, ny as f32, z as f32);
                if self.direct_line(here, target, radius, height, None)? != 1 {
                    continue;
                }
                links.push(Link { cost: abs(dx) + abs(dy), x: nx, y: ny, z: 0 });
                let key = |l: &Link| abs(l.x).wrapping_add(abs(l.y));
                let mut k = links.len() - 1;
                while k > 0 {
                    if key(&links[k]) <= key(&links[k - 1]) {
                        links.swap(k, k - 1);
                    }
                    k -= 1;
                }
            }
        }
        let rc: Rc<[Link]> = links.into();
        if !self.no_link_cache {
            self.grid_neighbor_cache.insert(cache_key, Rc::clone(&rc));
        }
        Ok(GridLinks::Many(rc))
    }

    fn compute_grid_shortcut(&mut self, here: Vec3, radius: f32, height: f32, x: i32, y: i32, z: i32) -> Checked<Option<Link>> {
        let (mut tx, mut ty) = (0i32, 0i32);
        let goal = self.info.v(GRID_FRAME + 0xc);
        let tolerance = self.info.i(STEP_TOLERANCE);
        if tolerance <= 1 {
            if self.direct_line(here, goal, radius, height, None)? == 1 {
                return Ok(Some(Link { cost: abs(x).wrapping_add(abs(y)), x: 0, y: 0, z: 0 }));
            }
        } else {
            let squared = x.wrapping_mul(x).wrapping_add(y.wrapping_mul(y)).wrapping_add(z.wrapping_mul(z));
            // fild, the CRT's sqrt of the double, stored as a float.
            let length = r((squared as f64).sqrt());
            tx = ftol(x as f64 / w(length) * tolerance as f64 / SHORTCUT);
            ty = ftol(y as f64 / w(length) * tolerance as f64 / SHORTCUT);
            if tolerance.wrapping_mul(tolerance) as f64 <= squared as f64 {
                let target = self.grid_point(tx as f32, ty as f32, 0.0);
                if self.direct_line(here, target, radius, height, None)? == 1 {
                    let cost = abs(x.wrapping_sub(tx)).wrapping_add(abs(y.wrapping_sub(ty)));
                    return Ok(Some(Link { cost, x: tx, y: ty, z: 0 }));
                }
            }
        }
        let (mut t, mut step) = (HALF, QUARTER);
        let mut found = None;
        while w(step) > SEARCH_END {
            let bx = ftol(tx.wrapping_sub(x) as f64 * w(t)).wrapping_add(x);
            let by = ftol(ty.wrapping_sub(y) as f64 * w(t)).wrapping_add(y);
            if bx != x || by != y {
                let target = self.grid_point_flat(bx as f32, by as f32);
                if self.direct_line(here, target, radius, height, None)? == 1 {
                    let cost = abs(x.wrapping_sub(bx)).wrapping_add(abs(y.wrapping_sub(by)));
                    found = Some(Link { cost, x: bx, y: by, z: 0 });
                    t = r(w(t) + w(step));
                } else {
                    t = r(w(t) - w(step));
                }
            }
            step = r(w(step) / 2.0);
        }
        Ok(found)
    }

    fn grid_search(&mut self, depth: i32, cost: i32, bound: i32, x: i32, y: i32, z: i32) -> Checked<bool> {
        self.info.set(GRID_PATH_COUNT, depth.wrapping_add(1) as u32);
        let d = usize::try_from(depth).map_err(|_| Bad)?;
        {
            let path = self.info.block_mut(GRID_PATH)?;
            path.set(2 * d, x as u32)?;
            path.set(2 * d + 1, y as u32)?;
        }
        let distance = abs(x).wrapping_add(abs(y));
        if self.info.i(GRID_BEST_DISTANCE) > distance {
            self.info.set(GRID_BEST_DISTANCE, distance as u32);
            let n = 2 * d + 2;
            let path: Vec<u32> = self.info.block(GRID_PATH)?.ok_or(Bad)?.words.get(..n).ok_or(Bad)?.to_vec();
            self.info.block_mut(GRID_BEST)?.words.get_mut(..n).ok_or(Bad)?.copy_from_slice(&path);
            self.info.set(GRID_BEST_COUNT, (d + 1) as u32);
        }
        if x == 0 && y == 0 && z == 0 {
            return Ok(true);
        }
        let tolerance = self.info.i(STEP_TOLERANCE);
        let squared = x.wrapping_mul(x).wrapping_add(y.wrapping_mul(y)).wrapping_add(z.wrapping_mul(z));
        if !(squared > tolerance.wrapping_mul(tolerance)) && depth > 0 {
            return Ok(true);
        }
        if bound < abs(x).wrapping_add(abs(y)).wrapping_sub(tolerance) {
            return Ok(false);
        }
        if let Some((held_cost, held_bound)) = self.grid_lookup(x, y)?
            && (cost > held_cost || held_bound >= bound)
        {
            return Ok(false);
        }
        self.area.grid_nodes = self.area.grid_nodes.wrapping_add(1);
        if self.area.grid_nodes >= MAX_NODES {
            self.area.grid_abort = 1;
        }
        let mut found = false;
        if self.area.grid_abort == 0 {
            let links = self.grid_links(cost, bound, x, y, z)?;
            for &link in links.as_slice() {
                if found || self.area.grid_abort != 0 {
                    break;
                }
                found = self.grid_search(depth + 1, cost.wrapping_add(link.cost), bound.wrapping_sub(link.cost), link.x, link.y, link.z)?;
            }
        }
        self.grid_store(x, y, cost, bound)?;
        Ok(found)
    }

    /// CSWSArea::PlotGridPath: a step of the grid search from the start to the goal
    /// (x and y only).
    pub fn plot_grid_path(&mut self, budget: u64) -> Checked<Outcome> {
        self.grid_neighbor_cache.clear();
        self.grid_shortcut_cache.clear();
        self.effects.push(Effect::GridSearched);
        let t0 = self.timer();
        self.area.walker_set = true;
        let start = [self.info.f(START), self.info.f(START + 4)];
        let goal = [self.info.f(GOAL), self.info.f(GOAL + 4)];
        let mut step = self.info.f(RADIUS);
        if step <= MIN_STEP {
            step = MIN_STEP;
        }
        let origin: Vec3 = [goal[0], goal[1], 0.0];
        let from: Vec3 = [start[0], start[1], 0.0];
        let along = scale(normalize(sub(from, origin)), step);
        let across: Vec3 = [along[1], -along[0], 0.0];
        let up: Vec3 = [0.0, 0.0, 1.0];
        let n = ftol(w(length(sub(from, origin))) / w(step) + 0.5);
        self.info.set(GRID_FRAME, 0);
        self.info.set(GRID_FRAME + 4, n as u32);
        self.info.set(GRID_FRAME + 8, 0);
        self.info.set_v(GRID_FRAME + 0xc, origin);
        self.info.set_v(GRID_FRAME + 0x18, across);
        self.info.set_v(GRID_FRAME + 0x24, along);
        self.info.set_v(GRID_FRAME + 0x30, up);
        self.info.set(GRID_STARTED, 1);
        let limit = n.wrapping_add(EXTRA);
        let words = limit.wrapping_mul(2).wrapping_add(4);
        let words = usize::try_from(words).map_err(|_| Bad)?;
        self.info.put(GRID_PATH, Some(Block::of(words, 4)?));
        if !self.info.has(GRID_BEST) {
            self.info.put(GRID_BEST, Some(Block::of(words, 4)?));
            self.info.set(GRID_BEST_COUNT, 0);
        }
        let moved_start = sub(from, self.info.v(GRID_SAVED_START));
        let moved_goal = sub(origin, self.info.v(GRID_SAVED_GOAL));
        let mut bound;
        if w(dot(moved_start, moved_start)) >= SAME_ENDS || w(dot(moved_goal, moved_goal)) >= SAME_ENDS {
            if let Some(table) = self.info.take(GRID_SAVED_TABLE)? {
                self.area.grid_table = Some(table);
            }
            self.clear_grid_table()?;
            bound = n.wrapping_add(2);
        } else {
            self.area.grid_table = self.info.take(GRID_SAVED_TABLE)?;
            bound = self.info.i(GRID_SAVED_BOUND).wrapping_add(2);
        }
        self.info.set_f(GRID_LIMIT, LIMIT_SEARCHING);
        let mut elapsed = self.timer().wrapping_sub(t0);
        let mut result = Outcome::InProgress;
        if self.info.u(GRID_STARTED) == 1 && self.info.u(REVERSED) == 1 {
            result = Outcome::Failed;
        }
        self.area.grid_nodes = 0;
        self.area.grid_abort = 0;
        let first_distance = 1i32.wrapping_add(n);
        if self.info.i(GRID_BEST_DISTANCE) > first_distance {
            self.info.set(GRID_BEST_DISTANCE, first_distance as u32);
        }
        let progress = self.info.i(GRID_BEST_DISTANCE);
        let mut rounds = 0;
        while bound < limit && result == Outcome::InProgress && elapsed < budget {
            rounds += 1;
            bound = bound.wrapping_add(2);
            self.area.grid_nodes = 0;
            self.area.grid_abort = 0;
            if self.grid_search(0, 0, bound, 0, n, 0)? {
                result = Outcome::Done;
            }
            elapsed = self.timer().wrapping_sub(t0);
            if self.info.u(GRID_STARTED) == 1 && self.info.i(GRID_BEST_COUNT) > 1 && result != Outcome::Done && rounds == 1 {
                let take = elapsed >= budget.wrapping_mul(4) || (elapsed >= budget && progress == self.info.i(GRID_BEST_DISTANCE));
                if take {
                    if self.area.grid_abort != 1 {
                        result = Outcome::Done;
                    }
                    let count = self.info.i(GRID_BEST_COUNT);
                    self.info.set(GRID_PATH_COUNT, count as u32);
                    let n = usize::try_from(count).map_err(|_| Bad)? * 2;
                    let best: Vec<u32> = self.info.block(GRID_BEST)?.ok_or(Bad)?.words.get(..n).ok_or(Bad)?.to_vec();
                    self.info.block_mut(GRID_PATH)?.words.get_mut(..n).ok_or(Bad)?.copy_from_slice(&best);
                }
            }
        }
        self.info.set_f(GRID_LIMIT, LIMIT_IDLE);
        if result != Outcome::Done {
            let fail = bound >= limit
                || (rounds == 1
                    && (elapsed >= budget.wrapping_mul(40)
                        || (elapsed >= budget.wrapping_mul(10) && progress == self.info.i(GRID_BEST_DISTANCE))));
            if fail {
                result = Outcome::Failed;
            }
        }
        if result == Outcome::InProgress {
            self.info.set_v(GRID_SAVED_START, from);
            self.info.set_v(GRID_SAVED_GOAL, origin);
            self.info.set(GRID_SAVED_BOUND, bound as u32);
            let table = self.area.grid_table.take();
            self.info.put(GRID_SAVED_TABLE, table);
        } else {
            let table = self.area.grid_table.take();
            self.free(table);
            self.info.set_v(GRID_SAVED_START, [0.0; 3]);
            self.info.set_v(GRID_SAVED_GOAL, [0.0; 3]);
            self.info.set(GRID_SAVED_BOUND, 0);
            self.info.put(GRID_SAVED_TABLE, None);
        }
        if result == Outcome::Done {
            let count = usize::try_from(self.info.i(GRID_PATH_COUNT)).map_err(|_| Bad)?;
            let mut out = Block::of(count, 8)?;
            out.set_f(0, from[0])?;
            out.set_f(1, from[1])?;
            let path = self.info.block(GRID_PATH)?.cloned().ok_or(Bad)?;
            for k in 1..count {
                let (i, j) = (path.u(2 * k)? as i32, path.u(2 * k + 1)? as i32);
                let p = self.grid_point(i as f32, j as f32, 0.0);
                out.set_f(2 * k, p[0])?;
                out.set_f(2 * k + 1, p[1])?;
            }
            self.info.set(WAYPOINT_COUNT, (count * 2) as u32);
            self.info.put(WAYPOINTS, Some(out));
        }
        if result != Outcome::InProgress {
            self.free_field(GRID_BEST);
        }
        self.free_field(GRID_PATH);
        if result == Outcome::Done {
            self.smooth_once()?;
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::Area;
    use crate::pathfind::{AreaScratch, Blocker, PathInfo, PathPoint, PathWorld, Planner};
    use crate::safe::NoAreaObjects;
    use crate::statics::{StaticBox, Statics};
    use crate::test_mesh::two_rooms;

    struct NoObjectsWorld {
        area: Area,
        clock: u64,
    }

    struct EmptyObjects;

    impl crate::safe::AreaObjects for EmptyObjects {
        fn count(&self) -> usize {
            NoAreaObjects.count()
        }
        fn id(&self, index: usize) -> u32 {
            NoAreaObjects.id(index)
        }
        fn x(&self, id: u32) -> Option<f32> {
            NoAreaObjects.x(id)
        }
        fn creature(&self, id: u32) -> Option<crate::safe::Creature> {
            NoAreaObjects.creature(id)
        }
        fn no_doors_or_placeables(&self, s: Vec3, e: Vec3, lo: f32, hi: f32, r: f32, leave: u32) -> Checked<bool> {
            NoAreaObjects.no_doors_or_placeables(s, e, lo, hi, r, leave)
        }
        fn no_doors_or_placeables_near(&self, s: Vec3, e: Vec3, lo: f32, hi: f32, r: f32) -> Checked<bool> {
            NoAreaObjects.no_doors_or_placeables_near(s, e, lo, hi, r)
        }
    }

    impl Statics for EmptyObjects {
        fn box_count(&self) -> usize {
            0
        }
        fn static_box(&self, _: usize) -> StaticBox {
            unreachable!()
        }
        fn door(&self, _: u32) -> Option<Option<u8>> {
            None
        }
        fn walkmesh_clear(&self, _: u32, _: Vec3, _: Vec3, _: f32, _: f32, _: f32, _: Option<&mut crate::collision::WalkHitInfo>) -> Checked<bool> {
            Ok(true)
        }
    }

    static EMPTY_OBJECTS: EmptyObjects = EmptyObjects;

    impl PathWorld for NoObjectsWorld {
        type Rooms = Area;
        type Objects = EmptyObjects;
        fn rooms(&self) -> &Self::Rooms {
            &self.area
        }
        fn objects(&self) -> &Self::Objects {
            &EMPTY_OBJECTS
        }
        fn surface_walk(&self, material: u32) -> Option<i32> {
            Some(self.area.materials.walk(material))
        }
        fn path_points(&self) -> &[PathPoint] {
            &[]
        }
        fn connections(&self) -> &[u32] {
            &[]
        }
        fn timer(&mut self) -> u64 {
            let t = self.clock;
            self.clock += 100;
            t
        }
        fn blocker(&mut self, _: u32) -> Blocker {
            Blocker::None
        }
        fn creature_radius(&self, _: u32) -> Option<(f32, Vec3)> {
            None
        }
        fn creature_78(&self, _: u32) -> Option<u32> {
            Some(1)
        }
        fn area_id(&self) -> Option<u32> {
            Some(1)
        }
    }

    /// Verifies that `plot_grid_path`'s per-call neighbor/shortcut cache produces bit-identical
    /// outcomes, waypoints, PathInfo words, AreaScratch, and timer_reads compared to uncached
    /// execution (`no_link_cache = true`) on both reachable detours and blocked/failing searches.
    #[test]
    fn grid_link_cache_matches_uncached_bit_for_bit() {
        for (start, goal) in [
            // Route around the central hole in room 0 (x in 2..3, y in 2..3).
            ([0.8f32, 2.5, 0.0], [4.2f32, 2.5, 0.0]),
            // Route across room seam around the wall in room 1.
            ([4.5f32, 3.0, 0.0], [8.0f32, 3.0, 0.0]),
            // Unreachable goal off the walkmesh (exercises multi-round IDA* + MAX_NODES abort).
            ([0.8f32, 2.5, 0.0], [2.5f32, 2.5, 0.0]),
        ] {
            let make_req = || {
                let mut info = PathInfo::zeroed();
                info.set(START_AREA, 1);
                info.set(GOAL_AREA, 1);
                info.set_v(START, start);
                info.set_v(GOAL, goal);
                info.set_f(RADIUS, 0.4);
                info.set_f(PERSONAL_SPACE, 0.4);
                info.set_f(HEIGHT, 1.8);
                info.set(GRID_ONLY, 1);
                info.set(STEP_TOLERANCE, 1);
                info
            };

            let mut w_cached = NoObjectsWorld { area: two_rooms(), clock: 0 };
            let mut p_cached = Planner::new(&mut w_cached, make_req(), AreaScratch::default());
            p_cached.no_link_cache = false;
            let out_cached = p_cached.plot_grid_path(100_000).unwrap();

            let mut w_ref = NoObjectsWorld { area: two_rooms(), clock: 0 };
            let mut p_ref = Planner::new(&mut w_ref, make_req(), AreaScratch::default());
            p_ref.no_link_cache = true;
            let out_ref = p_ref.plot_grid_path(100_000).unwrap();

            assert_eq!(out_cached, out_ref, "outcome mismatch for {start:?} -> {goal:?}");
            assert_eq!(p_cached.timer_reads, p_ref.timer_reads, "timer_reads mismatch");
            assert_eq!(p_cached.info, p_ref.info, "PathInfo mismatch for {start:?} -> {goal:?}");
            assert_eq!(p_cached.area, p_ref.area, "AreaScratch mismatch for {start:?} -> {goal:?}");
            assert_eq!(p_cached.effects, p_ref.effects, "effects mismatch");
        }
    }
}
