//! CSWSArea::ClosestPathPoint: the nearest path point a creature can walk to.

use tsl_formats::bwm::Vec3;

use super::field::*;
use super::{PathWorld, Planner};
use crate::collision::WalkHitInfo;
use crate::geometry::{r, w};
use crate::mesh::Checked;

/// The window ClosestPathPoint grows by each round, and its rounds.
const WINDOW: f32 = 10.0;
const ROUNDS: i32 = 50;

impl<W: PathWorld> Planner<'_, W> {
    /// CSWSArea::ClosestPathPoint for this request: the path point nearest `point`
    /// (squared distance in x and y) that a direct line from the point (at height 0, with a
    /// hit report) reaches, clear or blocked only by creatures. The points are sorted by x; the
    /// search looks within a window 10 around the point, growing by 10 (clamped in x to the
    /// points' range) for up to 50 rounds. None if none is found; Some(0) when the area has no
    /// path points.
    pub fn closest_path_point(&mut self, point: Vec3) -> Checked<Option<u32>> {
        let count = self.world.path_points().len() as u32;
        if count == 0 {
            return Ok(Some(0));
        }
        let (x, y) = (point[0], point[1]);
        let mut x_low = r(w(x) - w(WINDOW));
        let mut x_high = r(w(x) + w(WINDOW));
        let mut y_low = r(w(y) - w(WINDOW));
        let mut y_high = r(w(y) + w(WINDOW));
        let first_x = self.point(0)?.x;
        let last_x = self.point(count - 1)?.x;
        let mut best = None;
        let mut best_distance = f32::MAX;
        let mut from = 0u32;
        let radius = self.info.f(RADIUS);
        let height = self.info.f(HEIGHT);
        let mut tested = vec![false; count as usize];
        let mut rounds = ROUNDS;
        while best.is_none() && rounds > 0 {
            rounds -= 1;
            let mut index = from;
            while index < count {
                let p = self.point(index)?;
                if x_low > p.x {
                    from = index;
                    index += 1;
                    continue;
                }
                // (The engine then means to skip points within 0.01 of the point itself, but
                // its test can never pass.)
                if x_high < p.x {
                    break;
                }
                if !tested[index as usize] && !(y_low > p.y) && !(y_high < p.y) {
                    let dx = r(w(p.x) - w(x));
                    let dy = r(w(p.y) - w(y));
                    let distance = r(w(dx) * w(dx) + w(dy) * w(dy));
                    if best_distance > distance {
                        tested[index as usize] = true;
                        let mut report = WalkHitInfo::new();
                        let line = self.direct_line([x, y, 0.0], [p.x, p.y, 0.0], radius, height, Some(&mut report))?;
                        if line == 1 || line == -3 {
                            best_distance = distance;
                            best = Some(index);
                        }
                    }
                }
                index += 1;
            }
            if best.is_none() {
                x_low = r(w(x_low) - w(WINDOW));
                if !(first_x < x_low) {
                    x_low = first_x;
                }
                x_high = r(w(x_high) + w(WINDOW));
                if !(last_x > x_high) {
                    x_high = last_x;
                }
                y_low = r(w(y_low) - w(WINDOW));
                y_high = r(w(y_high) + w(WINDOW));
                while from > 0 && x_low < self.point(from)?.x {
                    from -= 1;
                }
            }
        }
        Ok(best)
    }
}
