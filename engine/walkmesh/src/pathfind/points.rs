use std::rc::Rc;

use tsl_formats::bwm::Vec3;

use super::field::*;
use super::{Block, Blocker, Effect, Outcome, PathWorld, Planner, ftol};
use crate::area::position_walkable;
use crate::geometry::{dot, length, normalize, r, scale, sub, w};
use crate::mesh::{Bad, Checked};
use crate::safe::{CreatureTest, no_creatures_on_line};
use crate::statics::no_non_walk_polys_detailed;

/// What made of a path point: its links (the point they lead to, the cost of the
/// link, the point's distance to the goal point) in the order the search takes them, and the
/// effects its link tests had (a placeable in a link's way).
#[derive(Debug)]
pub(super) struct Links {
    out: Vec<(u32, f32, f32)>,
    effects: Vec<Effect>,
}

/// Why leaves a link out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dropped {
    /// A placeable stands on the link (AsSWSPlaceable non-null: the notice is made).
    Placeable,
    /// A door with its Static flag stands on it.
    StaticDoor,
    /// A creature the link test names is not found (GetCreatureByGameObjectID).
    CreatureLost,
}

/// A link dropped, with the object that made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DroppedLink {
    pub from: u32,
    pub to: u32,
    pub object: u32,
    pub why: Dropped,
}

/// Where a graph search from a path point can go: the points the area's connections lead to
/// (`connections`: with no object in the way) and the points the links keeps lead
/// to (`reached`), and the links it dropped on the way (a log's reason for a search that can't
/// finish).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Reach {
    pub connections: Vec<u32>,
    pub reached: Vec<u32>,
    pub dropped: Vec<DroppedLink>,
}

/// The transposition tables (`super::TABLE_ENTRIES` of 16 bytes): two ways of 256.
const WAY: i32 = 0x100;
/// An empty graph-table entry's cost.
const EMPTY_COST: u32 = 0x7dcc_cccc;
/// The graph search's depth limit and node limit per round.
const MAX_DEPTH: i32 = 0x32;
const MAX_NODES: u32 = 0x1000;
/// The first bound is a quarter of the distance plus this; each round adds a quarter.
const FIRST_SLACK: f64 = 10.0;
const QUARTER: f64 = 0.25;
/// Ends this close (squared) to the last request's resume its search.
const SAME_ENDS: f64 = 9.999999747378752e-05;
/// ComputeSafeLocation's reach for unsafe ends.
const SAFE_REACH: f32 = 2.0;
/// The objects test along a link spans this far below and above its ends' heights.
const LINK_REACH: f32 = 1000.0;

/// The table slot of a point, `(17*x + 6000 + 23*y).rem_euclid(256)` of the truncated
/// coordinates so negative-coordinate maps stay in `0..256` instead of declining with `Bad`.
pub(super) fn slot(x: i32, y: i32) -> i32 {
    x.wrapping_mul(0x11).wrapping_add(6000).wrapping_add(y.wrapping_mul(0x17)).rem_euclid(256)
}

/// An entry's first word index in a table block, or Bad for a slot before the table (the
/// engine reads and writes the heap before it).
fn entry(slot: i32) -> Checked<usize> {
    usize::try_from(slot).map(|s| s * 4).map_err(|_| Bad)
}

impl<W: PathWorld> Planner<'_, W> {
    /// : the graph table (reused if the area has one), cleared. Bad when the
    /// area's isn't a table-sized block.
    fn clear_graph_table(&mut self) -> Checked<()> {
        self.area.graph_table = Some(Block::cleared_table(self.area.graph_table.take(), EMPTY_COST)?);
        Ok(())
    }

    /// : the cost and bound stored for the point at (x, y), if either way of its
    /// slot holds it.
    fn graph_lookup(&self, x: f32, y: f32) -> Checked<Option<(f32, f32)>> {
        let table = self.area.graph_table.as_ref().ok_or(Bad)?;
        let s = slot(ftol(w(x)), ftol(w(y)));
        for way in [s, s + WAY] {
            let e = entry(way)?;
            if x == table.f(e)? && y == table.f(e + 1)? {
                return Ok(Some((table.f(e + 2)?, table.f(e + 3)?)));
            }
        }
        Ok(None)
    }

    /// : stores (x, y, cost, bound) in the first way of the point's slot when that
    /// holds the same point or a worse entry (higher cost, or the same cost and a higher
    /// bound), else in the second way.
    fn graph_store(&mut self, x: f32, y: f32, cost: f32, bound: f32) -> Checked<()> {
        let table = self.area.graph_table.as_mut().ok_or(Bad)?;
        let mut s = slot(ftol(w(x)), ftol(w(y)));
        let e = entry(s)?;
        let same = x == table.f(e)? && y == table.f(e + 1)?;
        let held = table.f(e + 2)?;
        if !(same || cost < held || (cost == held && bound < table.f(e + 3)?)) {
            s += WAY;
        }
        let e = entry(s)?;
        for (k, v) in [x, y, cost, bound].into_iter().enumerate() {
            table.set_f(e + k, v)?;
        }
        Ok(())
    }

    fn links(&mut self, from: u32) -> Checked<Rc<Links>> {
        if self.no_link_cache {
            let first_effect = self.effects.len();
            let out = self.compute_links(from)?;
            self.links_computed += 1;
            return Ok(Rc::new(Links { out, effects: self.effects[first_effect..].to_vec() }));
        }
        if let Some(Some(known)) = self.link_cache.get(from as usize) {
            let known = Rc::clone(known);
            self.effects.extend(known.effects.iter().cloned());
            self.links_replayed += 1;
            return Ok(known);
        }
        let first_effect = self.effects.len();
        let out = self.compute_links(from)?;
        self.links_computed += 1;
        let links = Rc::new(Links { out, effects: self.effects[first_effect..].to_vec() });
        // `compute_links` found the point, so the index is one of the area's.
        let slot = from as usize;
        if self.link_cache.len() <= slot {
            self.link_cache.resize(slot + 1, None);
        }
        self.link_cache[slot] = Some(Rc::clone(&links));
        Ok(links)
    }

    /// : the links out of path point `from`, each with its cost (the link's
    /// length, or around a creature in its way) and its distance to the goal point, sorted by
    /// that distance (an insertion sort that moves equal ones). Links blocked by a placeable
    /// or by a door flagged, are dropped (a placeable with a notice); so is a link a
    /// creature blocks when the creature can't be found.
    fn compute_links(&mut self, from: u32) -> Checked<Vec<(u32, f32, f32)>> {
        let radius = self.info.f(RADIUS);
        let p = self.point(from)?;
        let a: Vec3 = [p.x, p.y, 0.0];
        let walker = self.info.walker();
        let goal = self.point(self.info.u(GOAL_POINT))?;
        let g: Vec3 = [goal.x, goal.y, 0.0];
        let mut out: Vec<(u32, f32, f32)> = Vec::new();
        let mut named: Option<u32> = None;
        let mut index = p.first;
        while index < p.first.wrapping_add(p.count) {
            let to = *self.world.connections().get(index as usize).ok_or(Bad)?;
            index += 1;
            let q = self.point(to)?;
            let b: Vec3 = [q.x, q.y, 0.0];
            let mut around = 0.0f32;
            // NoCreaturesOnLine (1, 0, its out-parameter, 0): a creature it names stays named
            // for the links after, as the engine's local does.
            let line = no_creatures_on_line(self.world.objects(), a, b, &walker, CreatureTest::SAFE_LOCATION)?;
            if let Some(out) = line.out {
                named = Some(out);
            }
            if line.blocker.is_some() {
                // The creature named in the way (a stale name if this one wasn't named).
                let d = sub(b, a);
                let side = normalize([r(-w(d[1])), d[0], d[2]]);
                let Some((its_radius, position)) = self.world.creature_radius(named.ok_or(Bad)?) else {
                    self.dropped.push(DroppedLink { from, to, object: named.unwrap_or(0), why: Dropped::CreatureLost });
                    continue;
                };
                let reach = r(w(its_radius) + w(radius));
                let s = scale(side, reach);
                let detour = [r(w(s[0]) + w(position[0])), r(w(s[1]) + w(position[1])), 0.0];
                let first = length(sub(detour, a));
                let second = length(sub(b, detour));
                around = r(w(second) + w(first));
            }
            let (z0, z1) = (0.0f32, 0.0f32);
            let low = r(w(if z1 > z0 { z0 } else { z1 }) - w(LINK_REACH));
            let high = r(w(if z1 < z0 { z0 } else { z1 }) + w(LINK_REACH));
            let (objects_clear, object) = no_non_walk_polys_detailed(self.world.objects(), a, b, low, high, radius, &[], None, false)?;
            if !objects_clear {
                let in_the_way = object.ok_or(Bad)?;
                let drop = match self.world.blocker(in_the_way) {
                    Blocker::Placeable => {
                        self.effects.push(Effect::PlaceableInTheWay { placeable: in_the_way });
                        Some(Dropped::Placeable)
                    }
                    Blocker::Door(true) => Some(Dropped::StaticDoor),
                    Blocker::Door(false) | Blocker::None | Blocker::Other => None,
                };
                if let Some(why) = drop {
                    self.dropped.push(DroppedLink { from, to, object: in_the_way, why });
                    continue;
                }
            }
            let cost = if around == 0.0 { length(sub(b, a)) } else { around };
            let to_goal = length(sub(b, g));
            out.push((to, cost, to_goal));
            let mut k = out.len() - 1;
            while k > 0 {
                if out[k - 1].2 >= out[k].2 {
                    out.swap(k, k - 1);
                }
                k -= 1;
            }
        }
        Ok(out)
    }

    /// Where a search from path point `start_point` can go (for the log of a search that cannot
    /// finish): the points the connections lead to, the points the links the engine keeps lead to
    /// and the links it dropped on the way. Changes nothing of the request or the area; the
    /// notices the link tests make are not kept.
    pub fn reach(&mut self, start_point: u32) -> Checked<Reach> {
        let first_effect = self.effects.len();
        let first_dropped = self.dropped.len();
        let count = self.world.path_points().len();
        let mut seen = vec![false; count];
        let mut connections = Vec::new();
        let mut stack = vec![start_point];
        while let Some(i) = stack.pop() {
            if i as usize >= count || std::mem::replace(&mut seen[i as usize], true) {
                continue;
            }
            connections.push(i);
            let p = self.point(i)?;
            for k in 0..p.count {
                stack.push(*self.world.connections().get(p.first.wrapping_add(k) as usize).ok_or(Bad)?);
            }
        }
        let mut seen = vec![false; count];
        let mut reached = Vec::new();
        let mut stack = vec![start_point];
        while let Some(i) = stack.pop() {
            if i as usize >= count || std::mem::replace(&mut seen[i as usize], true) {
                continue;
            }
            reached.push(i);
            for &(to, _, _) in &self.links(i)?.out {
                stack.push(to);
            }
        }
        let dropped = self.dropped.split_off(first_dropped);
        self.effects.truncate(first_effect);
        Ok(Reach { connections, reached, dropped })
    }

    fn search(&mut self, depth: i32, cost: f32, bound: f32, point: u32, goal: u32) -> Checked<bool> {
        self.info.set(POINT_PATH_COUNT, (depth + 1) as u32);
        self.info.block_mut(POINT_PATH)?.set(depth as usize, point)?;
        let (p, g) = (self.point(point)?, self.point(goal)?);
        let here: Vec3 = [p.x, p.y, 0.0];
        let distance = length(sub([g.x, g.y, 0.0], here));
        if distance < self.info.f(GRAPH_BEST_DISTANCE) {
            self.info.set_f(GRAPH_LAST_DISTANCE, distance);
            let n = (depth + 1) as usize;
            let path: Vec<u32> = self.info.block(POINT_PATH)?.ok_or(Bad)?.words.get(..n).ok_or(Bad)?.to_vec();
            let best = self.info.block_mut(GRAPH_BEST)?;
            best.words.get_mut(..n).ok_or(Bad)?.copy_from_slice(&path);
            self.info.set(GRAPH_BEST_COUNT, n as u32);
        }
        if point == goal {
            return Ok(true);
        }
        if distance > bound {
            return Ok(false);
        }
        if let Some((held_cost, held_bound)) = self.graph_lookup(here[0], here[1])?
            && (held_cost < cost || bound <= held_bound)
        {
            return Ok(false);
        }
        if depth > MAX_DEPTH {
            self.area.graph_abort = 1;
            return Ok(false);
        }
        self.area.graph_nodes = self.area.graph_nodes.wrapping_add(1);
        if self.area.graph_nodes >= MAX_NODES {
            self.area.graph_abort = 1;
        }
        let links = self.links(point)?;
        self.graph_store(here[0], here[1], cost, bound)?;
        let mut found = false;
        for &(to, step, _) in &links.out {
            if found || self.area.graph_abort != 0 {
                break;
            }
            found = self.search(depth + 1, r(w(cost) + w(step)), r(w(bound) - w(step)), to, goal)?;
        }
        Ok(found)
    }

    /// 1. Ends that aren't safe (TestSafeLocationPoint) move to the nearest safe spot
    /// (ComputeSafeLocation, reach 2, in sight; the creature is moved there if the start
    /// changed), and each end gets its nearest reachable path point (ClosestPathPoint)
    /// none: fail.
    /// 4. The graph search between them, iterative deepening on the bound (a quarter of the
    /// ends' distance plus 10, a quarter more each round) while the time lasts; a search
    /// for the same ends as last time resumes its bound and table. An aborted round fails.
    /// 2. The start joined to the first path point: a direct line, or a grid search.
    /// 3. The last path point joined to the goal (a creature in the way is accepted).
    /// A failed join drops that end's path point and tries the next.
    /// 5. The head, the path points and the tail joined into the waypoints and
    /// smoothed a slice at a time.
    pub fn plot_path_point_path(&mut self, budget: u64) -> Checked<Outcome> {
        let mut start = self.info.v(START);
        let mut goal = self.info.v(GOAL);
        let t0 = self.timer();
        let (start_point, goal_point);
        if self.info.u(POINT_STATE) == 1 {
            let start_safe = self.test_safe_location_point(start)?;
            let goal_safe = self.test_safe_location_point(goal)?;
            if !start_safe || !goal_safe {
                if !start_safe {
                    let before = start;
                    if let Some(safe) = self.compute_safe_location(start, SAFE_REACH, true)? {
                        start = safe;
                    }
                    if start != before && self.world.creature_78(self.info.u(CREATURE)).is_some() {
                        self.effects.push(Effect::SetPosition { creature: self.info.u(CREATURE), position: start });
                    }
                    self.info.set_v(START, start);
                    position_walkable(self.world.rooms(), start, |m| self.world.surface_walk(m))?;
                }
                if !goal_safe {
                    if let Some(safe) = self.compute_safe_location(goal, SAFE_REACH, true)? {
                        goal = safe;
                    }
                    self.info.set_v(GOAL, goal);
                    position_walkable(self.world.rooms(), goal, |m| self.world.surface_walk(m))?;
                }
            }
            let Some(s) = self.closest_path_point(start)? else {
                self.info.set(POINT_STATE, 1);
                return Ok(Outcome::Failed);
            };
            let Some(g) = self.closest_path_point(goal)? else {
                self.info.set(POINT_STATE, 1);
                return Ok(Outcome::Failed);
            };
            start_point = s;
            goal_point = g;
            self.info.set(START_POINT, s);
            self.info.set(GOAL_POINT, g);
            self.info.set(POINT_STATE, 4);
            if self.timer().wrapping_sub(t0) > budget {
                return Ok(Outcome::InProgress);
            }
        } else {
            start_point = self.info.u(START_POINT);
            goal_point = self.info.u(GOAL_POINT);
        }
        if start_point == goal_point && self.info.u(POINT_STATE) == 4 {
            self.info.set(POINT_PATH_COUNT, 1);
            let path = Block { at: None, words: vec![start_point] };
            self.free_field(POINT_PATH);
            self.info.put(POINT_PATH, Some(path));
            self.info.set(POINT_STATE, 2);
        }
        if self.info.u(POINT_STATE) == 4 {
            return self.graph_search(start, goal, start_point, goal_point, t0, budget);
        }
        if self.info.u(POINT_STATE) == 2 {
            match self.join_head(&mut start, &mut goal, start_point, goal_point, budget)? {
                Some(outcome) => return Ok(outcome),
                None => {
                    if self.timer().wrapping_sub(t0) > budget {
                        return Ok(Outcome::InProgress);
                    }
                }
            }
        }
        if self.info.u(POINT_STATE) == 3 {
            match self.join_tail(&mut start, &mut goal, start_point, goal_point, budget)? {
                Some(outcome) => return Ok(outcome),
                None => {
                    if self.timer().wrapping_sub(t0) > budget {
                        return Ok(Outcome::InProgress);
                    }
                }
            }
        }
        if self.info.u(POINT_STATE) != 5 {
            // Another state: the engine returns an unset local.
            return Err(Bad);
        }
        if self.info.u(SMOOTH_STATE) == 0 {
            let t1 = self.timer();
            self.assemble()?;
            let spent = self.timer().wrapping_sub(t1);
            if spent > self.world.smoothing_slice() as i64 as u64 {
                return Ok(Outcome::InProgress);
            }
        }
        if self.smooth_step()? {
            return Ok(Outcome::InProgress);
        }
        self.info.set(POINT_STATE, 1);
        Ok(Outcome::Done)
    }

    /// State 4: the graph search's rounds for this step.
    fn graph_search(&mut self, start: Vec3, goal: Vec3, start_point: u32, goal_point: u32, t0: u64, budget: u64) -> Checked<Outcome> {
        // The link tests are kept for the rounds of this call only (`links`).
        self.link_cache.clear();
        self.info.set(START_POINT, start_point);
        self.info.set(GOAL_POINT, goal_point);
        let distance = length(sub(goal, start));
        let count = self.world.path_points().len();
        self.area.point_count = count as u32;
        let path = Block::of(count, 4)?;
        self.free_field(POINT_PATH);
        self.info.put(POINT_PATH, Some(path));
        if !self.info.has(GRAPH_BEST) {
            self.info.put(GRAPH_BEST, Some(Block::of(count, 4)?));
        }
        let moved_start = sub(start, self.info.v(GRAPH_SAVED_START));
        let moved_goal = sub(goal, self.info.v(GRAPH_SAVED_GOAL));
        let step = r(w(distance) * QUARTER);
        let mut bound;
        if w(dot(moved_start, moved_start)) >= SAME_ENDS || w(dot(moved_goal, moved_goal)) >= SAME_ENDS {
            if let Some(table) = self.info.take(GRAPH_SAVED_TABLE)? {
                self.area.graph_table = Some(table);
            }
            self.clear_graph_table()?;
            bound = r(w(distance) * QUARTER + FIRST_SLACK);
            self.info.set_f(GRAPH_LAST_DISTANCE, bound);
        } else {
            self.area.graph_table = self.info.take(GRAPH_SAVED_TABLE)?;
            if self.area.graph_table.is_none() {
                self.clear_graph_table()?;
            }
            bound = r(w(self.info.f(GRAPH_SAVED_BOUND)) + w(step));
        }
        let mut elapsed = self.timer().wrapping_sub(t0);
        let mut found = false;
        self.area.graph_nodes = 0;
        self.area.graph_abort = 0;
        if distance < self.info.f(GRAPH_BEST_DISTANCE) {
            self.info.set_f(GRAPH_BEST_DISTANCE, distance);
        }
        let mut rounds = 0;
        while rounds == 0 || (!found && elapsed < budget) {
            rounds += 1;
            bound = r(w(bound) + w(step));
            self.area.graph_nodes = 0;
            self.area.graph_abort = 0;
            self.area.searching = true;
            if self.search(0, 0.0, bound, start_point, goal_point)? {
                found = true;
            }
            if self.area.graph_abort != 0 {
                let table = self.area.graph_table.take();
                self.free(table);
                self.info.set_v(GRAPH_SAVED_START, [0.0; 3]);
                self.info.set_v(GRAPH_SAVED_GOAL, [0.0; 3]);
                self.info.set(GRAPH_SAVED_BOUND, 0);
                self.info.put(GRAPH_SAVED_TABLE, None);
                return Ok(Outcome::Failed);
            }
            self.area.searching = false;
            elapsed = self.timer().wrapping_sub(t0);
        }
        if !found {
            self.info.set_v(GRAPH_SAVED_START, start);
            self.info.set_v(GRAPH_SAVED_GOAL, goal);
            self.info.set_f(GRAPH_SAVED_BOUND, bound);
            let table = self.area.graph_table.take();
            self.info.put(GRAPH_SAVED_TABLE, table);
            return Ok(Outcome::InProgress);
        }
        let table = self.area.graph_table.take();
        self.free(table);
        self.info.set_v(GRAPH_SAVED_START, [0.0; 3]);
        self.info.set_v(GRAPH_SAVED_GOAL, [0.0; 3]);
        self.info.set(GRAPH_SAVED_BOUND, 0);
        self.info.put(GRAPH_SAVED_TABLE, None);
        self.free_field(GRAPH_BEST);
        self.info.set(POINT_STATE, 2);
        Ok(Outcome::InProgress)
    }

    /// A grid search joining `from` to `to` for the path-point planner ( set: no
    /// smoothing), the request's ends kept and restored around it. Its waypoints move to
    /// `field`/`count` when found. Returns its answer, and the ends as restored.
    #[allow(clippy::too_many_arguments)]
    fn join(&mut self, start: &mut Vec3, goal: &mut Vec3, set_start: Option<[f32; 2]>, set_goal: Option<[f32; 2]>, field: usize, count: usize, budget: u64) -> Checked<Outcome> {
        self.info.set_v(SAVED_START, *start);
        self.info.set_v(SAVED_GOAL, *goal);
        if let Some([x, y]) = set_goal {
            self.info.set_f(GOAL, x);
            self.info.set_f(GOAL + 4, y);
        }
        if let Some([x, y]) = set_start {
            self.info.set_f(START, x);
            self.info.set_f(START + 4, y);
        }
        self.info.set(JOINING, 1);
        let outcome = self.plot_grid_path(budget)?;
        self.info.set(JOINING, 0);
        *start = self.info.v(SAVED_START);
        *goal = self.info.v(SAVED_GOAL);
        if set_goal.is_some() {
            self.info.set_f(GOAL, goal[0]);
            self.info.set_f(GOAL + 4, goal[1]);
        }
        if set_start.is_some() {
            self.info.set_f(START, start[0]);
            self.info.set_f(START + 4, start[1]);
        }
        if outcome == Outcome::Done {
            let n = self.info.u(WAYPOINT_COUNT);
            let points = self.info.take(WAYPOINTS)?;
            self.info.set(count, n);
            self.free_field(field);
            self.info.put(field, points);
            self.info.set(WAYPOINT_COUNT, 0);
        }
        Ok(outcome)
    }

    /// State 2: the start joined to the first path point. Some(answer) when the step ends
    /// here; None when it goes on to state 3 (the caller checks the time first).
    fn join_head(&mut self, start: &mut Vec3, goal: &mut Vec3, start_point: u32, goal_point: u32, budget: u64) -> Checked<Option<Outcome>> {
        let p = self.point(start_point)?;
        self.info.set(SKIP_CREATURES, u32::from(start_point != goal_point));
        let (radius, height) = (self.info.f(RADIUS), self.info.f(HEIGHT));
        let outcome = if self.direct_line(*start, [p.x, p.y, 0.0], radius, height, None)? == 1 {
            let head = Block { at: None, words: vec![start[0].to_bits(), start[1].to_bits(), p.x.to_bits(), p.y.to_bits()] };
            self.info.set(HEAD_COUNT, 4);
            self.free_field(HEAD);
            self.info.put(HEAD, Some(head));
            Outcome::Done
        } else {
            self.join(start, goal, None, Some([p.x, p.y]), HEAD, HEAD_COUNT, budget)?
        };
        self.info.set(SKIP_CREATURES, 0);
        match outcome {
            Outcome::Done => {
                self.info.set(POINT_STATE, 3);
                Ok(None)
            }
            Outcome::Failed => {
                let n = self.info.i(POINT_PATH_COUNT);
                if n > 1 {
                    let path = self.info.block_mut(POINT_PATH)?;
                    for k in 1..n as usize {
                        let v = path.u(k)?;
                        path.set(k - 1, v)?;
                    }
                    let first = path.u(0)?;
                    self.info.set(POINT_PATH_COUNT, (n - 1) as u32);
                    self.info.set(START_POINT, first);
                    self.info.set(POINT_STATE, 2);
                    return Ok(Some(Outcome::InProgress));
                }
                self.info.set(POINT_STATE, 1);
                Ok(Some(Outcome::Failed))
            }
            Outcome::InProgress => Ok(Some(Outcome::InProgress)),
        }
    }

    /// State 3: the last path point joined to the goal (a creature in the way is accepted).
    fn join_tail(&mut self, start: &mut Vec3, goal: &mut Vec3, start_point: u32, goal_point: u32, budget: u64) -> Checked<Option<Outcome>> {
        let q = self.point(goal_point)?;
        self.info.set(SKIP_CREATURES, u32::from(start_point != goal_point));
        let (radius, height) = (self.info.f(RADIUS), self.info.f(HEIGHT));
        let line = self.direct_line(*goal, [q.x, q.y, 0.0], radius, height, None)?;
        let outcome = if line == 1 || line == -3 {
            let tail = Block { at: None, words: vec![q.x.to_bits(), q.y.to_bits(), goal[0].to_bits(), goal[1].to_bits()] };
            self.info.set(TAIL_COUNT, 4);
            self.free_field(TAIL);
            self.info.put(TAIL, Some(tail));
            Outcome::Done
        } else {
            self.join(start, goal, Some([q.x, q.y]), None, TAIL, TAIL_COUNT, budget)?
        };
        self.info.set(SKIP_CREATURES, 0);
        match outcome {
            Outcome::Done => {
                self.info.set(POINT_STATE, 5);
                self.info.set(SMOOTH_STATE, 0);
                Ok(None)
            }
            Outcome::Failed => {
                let n = self.info.i(POINT_PATH_COUNT);
                if n > 1 {
                    self.info.set(POINT_PATH_COUNT, (n - 1) as u32);
                    let previous = self.info.block(POINT_PATH)?.ok_or(Bad)?.u(n as usize - 2)?;
                    self.info.set(GOAL_POINT, previous);
                    self.info.set(POINT_STATE, 3);
                    return Ok(Some(Outcome::InProgress));
                }
                self.info.set(POINT_STATE, 1);
                Ok(Some(Outcome::Failed))
            }
            Outcome::InProgress => Ok(Some(Outcome::InProgress)),
        }
    }

    /// State 5's first part: head (less its last point), the path points, tail (less its
    /// first point) into the waypoints. The block's first four bytes start as the count's low
    /// byte (a memset with its arguments swapped); the old waypoints are left as they are.
    fn assemble(&mut self) -> Checked<()> {
        let n = self.info.i(POINT_PATH_COUNT);
        let head_count = self.info.i(HEAD_COUNT);
        let tail_count = self.info.i(TAIL_COUNT);
        let total = head_count.wrapping_add(n.wrapping_mul(2)).wrapping_sub(4).wrapping_add(tail_count);
        let size = usize::try_from(total).map_err(|_| Bad)?;
        let mut out = Block::of(size, 4)?;
        if let Some(first) = out.words.first_mut() {
            *first = u32::from_ne_bytes([total as u8; 4]);
        }
        let mut k = 0usize;
        let head = self.info.block(HEAD)?.cloned();
        for i in 0..head_count.wrapping_sub(2).max(0) as usize {
            out.set(k, head.as_ref().ok_or(Bad)?.u(i)?)?;
            k += 1;
        }
        let path = self.info.block(POINT_PATH)?.cloned();
        for i in 0..n.max(0) as usize {
            let p = self.point(path.as_ref().ok_or(Bad)?.u(i)?)?;
            out.set_f(k, p.x)?;
            out.set_f(k + 1, p.y)?;
            k += 2;
        }
        let tail = self.info.block(TAIL)?.cloned();
        for i in 2..tail_count.max(2) as usize {
            out.set(k, tail.as_ref().ok_or(Bad)?.u(i)?)?;
            k += 1;
        }
        self.info.set(HEAD_COUNT, 0);
        self.free_field(HEAD);
        self.info.set(TAIL_COUNT, 0);
        self.free_field(TAIL);
        self.info.set(WAYPOINT_COUNT, total as u32);
        self.info.put(WAYPOINTS, Some(out));
        self.free_field(POINT_PATH);
        self.info.set(SMOOTH_STATE, 1);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn slots_wrap_non_negative_for_negative_coords() {
        assert_eq!(super::slot(0, 0), 6000 % 256);
        assert_eq!(super::slot(10, 20), (170 + 6000 + 460) % 256);
        let neg = super::slot(-400, 0);
        assert!((0..256).contains(&neg), "slot={neg}");
        assert_eq!(neg, (-6800i32 + 6000).rem_euclid(256));
        assert!(super::entry(neg).is_ok());
        assert!(super::entry(neg + super::WAY).is_ok());
        let deep_neg = super::slot(-2073, -2917);
        assert!((0..256).contains(&deep_neg));
    }
}
