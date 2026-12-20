use tsl_formats::bwm::Vec3;

use super::field::*;
use super::{Block, PathWorld, Planner};
use crate::geometry::{add, dot, normalize, r, scale, sqrt_f, sub, w};
use crate::mesh::Checked;

/// The step's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Still searching: call again next frame.
    InProgress = 1,
    Done = 2,
    /// No path.
    Failed = 3,
}

impl Outcome {
    pub fn from_code(code: u32) -> Option<Outcome> {
        match code {
            1 => Some(Outcome::InProgress),
            2 => Some(Outcome::Done),
            3 => Some(Outcome::Failed),
            _ => None,
        }
    }
}

/// The binary search's first step and the size it stops below.
const HALF: f32 = 0.5;
const QUARTER: f32 = 0.25;
const SEARCH_END: f32 = 0.005;
/// Walks shorter than this (squared) aren't pulled back.
const TINY: f64 = 9.99999905104687e-09;
/// The stop-short distance's slack.
const STOP_SLACK: f32 = 0.001;
/// Steps after which a request still searching fails.
const MAX_STEPS: i32 = 100;

impl<W: PathWorld> Planner<'_, W> {
    /// The 2-point path from `start` to `end` in the smoothed waypoints (the old block is left,
    /// as the engine leaves it).
    fn two_points(&mut self, start: [f32; 2], end: [f32; 2]) {
        let block = Block { at: None, words: vec![start[0].to_bits(), start[1].to_bits(), end[0].to_bits(), end[1].to_bits()] };
        self.info.set(SMOOTH_COUNT, 4);
        self.info.put(SMOOTH, Some(block));
    }

    /// : one step of the request, with `budget` microseconds of the timer.
    pub fn plan(&mut self, budget: u64) -> Checked<Outcome> {
        let start = [self.info.f(START), self.info.f(START + 4)];
        let mut goal = [self.info.f(GOAL), self.info.f(GOAL + 4)];
        let radius = self.info.f(RADIUS);
        let height = self.info.f(HEIGHT);
        if self.world.area_id() != Some(self.info.u(START_AREA)) {
            return Ok(Outcome::Failed);
        }
        let steps = self.info.i(STEPS).wrapping_add(1);
        self.info.set(STEPS, steps as u32);
        self.area.walker_set = true;
        let stop = self.info.f(STOP_SHORT);
        if w(stop) > w(STOP_SLACK) && self.info.u(NO_STOP_SHORT) == 0 {
            let s: Vec3 = [start[0], start[1], 0.0];
            let g: Vec3 = [goal[0], goal[1], 0.0];
            let d = sub(g, s);
            let distance = dot(d, d);
            let mut pulled = g;
            if w(distance) >= TINY {
                let back = normalize(sub(s, g));
                pulled = if w(distance) > w(stop) * w(stop) {
                    add(g, scale(back, r(w(stop) - w(STOP_SLACK))))
                } else {
                    add(g, scale(back, sqrt_f(distance)))
                };
            }
            goal = [pulled[0], pulled[1]];
        }
        let flat = |p: [f32; 2]| -> Vec3 { [p[0], p[1], 0.0] };
        let mut line = if steps == 1 {
            let code = self.direct_line(flat(start), flat(goal), radius, height, None)?;
            self.info.set(DIRECT, code as u32);
            code
        } else {
            self.info.i(DIRECT)
        };
        if self.info.u(SHORTEN) == 1 {
            if line != 1 && self.info.u(REVERSED) == 0 {
                let (mut t, mut step) = (HALF, QUARTER);
                let mut furthest = None;
                while step > SEARCH_END {
                    let x = r((w(goal[0]) - w(start[0])) * w(t) + w(start[0]));
                    let y = r((w(goal[1]) - w(start[1])) * w(t) + w(start[1]));
                    if self.direct_line(flat(start), [x, y, 0.0], radius, height, None)? == 1 {
                        t = r(w(t) + w(step));
                        furthest = Some([x, y]);
                    } else {
                        t = r(w(t) - w(step));
                    }
                    step = r(w(step) / 2.0);
                }
                match furthest {
                    Some(p) => {
                        goal = p;
                        line = 1;
                    }
                    None => line = -4,
                }
            }
            self.info.set(GRID_ONLY, 0);
            self.info.set(SHORTEN, 0);
        }
        let mut result;
        if line == 1 {
            self.two_points(start, goal);
            result = Outcome::Done;
        } else if self.world.creature_78(self.info.u(CREATURE)) == Some(0) {
            result = Outcome::Failed;
        } else {
            result = if self.info.u(GRID_ONLY) != 0 {
                self.plot_grid_path(budget)?
            } else if (-3..=0).contains(&line) {
                if !self.world.path_points().is_empty() { self.plot_path_point_path(budget)? } else { self.plot_grid_path(budget)? }
            } else {
                Outcome::Failed
            };
            if self.info.i(STEPS) > MAX_STEPS && result == Outcome::InProgress {
                result = Outcome::Failed;
            }
        }
        if result == Outcome::Failed {
            if self.info.u(OWNER) == 0 {
                self.info.set(REVERSED, 0);
                let start = [self.info.f(START), self.info.f(START + 4)];
                let goal = [self.info.f(GOAL), self.info.f(GOAL + 4)];
                let origin: Vec3 = [start[0], start[1], 0.0];
                let span = sub([goal[0], goal[1], 0.0], origin);
                let (mut t, mut step) = (HALF, QUARTER);
                let mut furthest = None;
                if line != -1 {
                    while step > SEARCH_END {
                        let p = add(origin, scale(span, t));
                        if self.direct_line(origin, p, radius, height, None)? == 1 {
                            furthest = Some(p);
                            t = r(w(t) + w(step));
                        } else {
                            t = r(w(t) - w(step));
                        }
                        step = r(w(step) / 2.0);
                    }
                }
                if let Some(p) = furthest {
                    self.two_points(start, [p[0], p[1]]);
                    result = Outcome::Done;
                }
            }
            self.info.set(POINT_STATE, 1);
        }
        if result == Outcome::Done && self.info.u(REVERSED) == 1 {
            let count = self.info.u(SMOOTH_COUNT) as usize;
            let old = self.info.take(SMOOTH)?;
            let mut reversed = Block::of(count, 4)?;
            if let Some(old) = &old {
                let (mut i, mut j) = (0usize, count as isize - 2);
                while i < count {
                    reversed.set(i, old.u(j as usize)?)?;
                    reversed.set(i + 1, old.u(j as usize + 1)?)?;
                    i += 2;
                    j -= 2;
                }
            }
            self.info.put(SMOOTH, Some(reversed));
            self.free(old);
            self.info.set(REVERSED, 0);
            // : the ends swapped back.
            for (a, b) in [(GOAL, START), (GOAL + 4, START + 4), (GOAL + 8, START + 8), (GOAL_AREA, START_AREA)] {
                let (x, y) = (self.info.u(a), self.info.u(b));
                self.info.set(a, y);
                self.info.set(b, x);
            }
        }
        if result == Outcome::Done && line != 1 && w(stop) > w(STOP_SLACK) && self.info.u(NO_STOP_SHORT) == 0 {
            self.trim_stop_short(stop)?;
        }
        if matches!(result, Outcome::Failed | Outcome::Done) {
            self.info.set(DONE, 1);
        }
        Ok(result)
    }

    /// Trims the tail of a non-direct smoothed path (grid search, path-point planner, or
    /// failed-request fallback) so its final waypoint stops `stop - STOP_SLACK` short of
    /// `GOAL`, matching the direct-line pullback at lines 76-91. Prevents dispatched mine
    /// approaches (e.g. around a companion) from walking all the way onto a mine's 1.5 m
    /// trigger edge and detonating it before `DisarmMine`/`RecoverMine` can run.
    fn trim_stop_short(&mut self, stop: f32) -> Checked<()> {
        if let Some(old) = trim_stop_short_info(&mut self.info, stop)? {
            self.free(Some(old));
        }
        Ok(())
    }
}

fn trim_stop_short_info(info: &mut super::PathInfo, stop: f32) -> Checked<Option<Block>> {
    let count = info.u(SMOOTH_COUNT) as usize;
    if count < 4 || count % 2 != 0 {
        return Ok(None);
    }
    let goal = [info.f(GOAL) as f64, info.f(GOAL + 4) as f64];
    let want = (w(stop) - w(STOP_SLACK)).max(0.0);
    let want_sq = want * want;
    let Some(block) = info.block(SMOOTH)?.cloned() else {
        return Ok(None);
    };
    let mut pts = Vec::with_capacity(count / 2);
    for i in (0..count).step_by(2) {
        pts.push([block.f(i)? as f64, block.f(i + 1)? as f64]);
    }
    let dist_sq = |p: [f64; 2]| {
        let dx = p[0] - goal[0];
        let dy = p[1] - goal[1];
        dx * dx + dy * dy
    };
    if dist_sq(*pts.last().unwrap()) >= want_sq {
        return Ok(None);
    }
    while pts.len() > 2 && dist_sq(pts[pts.len() - 2]) < want_sq {
        pts.pop();
    }
    let n = pts.len();
    let a = pts[n - 2];
    let b = pts[n - 1];
    if dist_sq(a) < want_sq {
        // Even the starting point is already within stop-short of GOAL: stay at start.
        pts[n - 1] = a;
    } else {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let fx = a[0] - goal[0];
        let fy = a[1] - goal[1];
        let qa = dx * dx + dy * dy;
        if qa > TINY {
            let qb = 2.0 * (fx * dx + fy * dy);
            let qc = fx * fx + fy * fy - want_sq;
            let disc = (qb * qb - 4.0 * qa * qc).max(0.0);
            let t = ((-qb - disc.sqrt()) / (2.0 * qa)).clamp(0.0, 1.0);
            pts[n - 1] = [a[0] + t * dx, a[1] + t * dy];
        }
    }
    let mut out = Block::of(pts.len() * 2, 4)?;
    for (k, p) in pts.iter().enumerate() {
        out.set_f(2 * k, p[0] as f32)?;
        out.set_f(2 * k + 1, p[1] as f32)?;
    }
    info.set(SMOOTH_COUNT, (pts.len() * 2) as u32);
    let old = info.take(SMOOTH)?;
    info.put(SMOOTH, Some(out));
    Ok(old)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pathfind::PathInfo;

    #[test]
    fn detoured_mine_approach_stops_short_outside_trap_radius() {
        let mut info = PathInfo::zeroed();
        // Mine center at (5.57, 34.35), trap_radius = 1.50 -> trigger_nearest_point = (5.57, 32.85).
        info.set_v(GOAL, [5.57, 32.85, 0.0]);
        let stop = 1.10_f32;
        info.set_f(STOP_SHORT, stop);
        // Simulated dispatched smoothed path around a companion to GOAL on the mine edge.
        let coords = [5.57_f32, 29.0, 4.30, 30.80, 5.57, 32.85];
        let mut smooth = Block::of(coords.len(), 4).unwrap();
        for (i, &c) in coords.iter().enumerate() {
            smooth.set_f(i, c).unwrap();
        }
        info.set(SMOOTH_COUNT, coords.len() as u32);
        info.put(SMOOTH, Some(smooth));

        let _ = trim_stop_short_info(&mut info, stop).unwrap();

        let n = info.u(SMOOTH_COUNT) as usize;
        let out = info.block(SMOOTH).unwrap().unwrap();
        let end = [out.f(n - 2).unwrap(), out.f(n - 1).unwrap()];
        let dist_to_goal = ((end[0] - 5.57).hypot(end[1] - 32.85)) as f64;
        let dist_to_mine_center = (end[0] - 5.57).hypot(end[1] - 34.35);
        assert!((dist_to_goal - (stop - STOP_SLACK) as f64).abs() < 1e-3, "end={end:?} dist_to_goal={dist_to_goal}");
        assert!(dist_to_mine_center > 2.3, "end={end:?} must stay well outside 1.50 m trap_radius (got {dist_to_mine_center})");
    }
}
