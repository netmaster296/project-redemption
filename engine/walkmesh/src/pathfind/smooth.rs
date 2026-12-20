use tsl_formats::bwm::Vec3;

use super::field::*;
use super::{Block, Effect, PathWorld, Planner, ftol};
use crate::geometry::{length, r, sqrt_f, w};
use crate::mesh::{Bad, Checked};

/// Segments at least this long are split.
const SPLIT: f64 = 1.1;
/// The sliced passes' split thresholds: the first pass, then the others.
const SPLIT_FIRST: f32 = 5.0;
const SPLIT_LATER: f32 = 1.1;
/// The sliced passes widen the radius by this.
const SLACK: f32 = 0.001;
/// Corners straighter than this (cosine) are left; segments shorter than this aren't cut.
const STRAIGHT: f32 = 0.9;
const SHORT: f32 = 1e-4;
/// The corner cut's binary search ends below this length.
const CUT_END: f32 = 0.1;

/// A pass's output buffer, written as the engine writes it.
struct Out {
    block: Block,
    count: i32,
}

impl Out {
    fn last(&self) -> Checked<[f32; 2]> {
        let n = usize::try_from(self.count).map_err(|_| Bad)?;
        Ok([self.block.f(n.checked_sub(2).ok_or(Bad)?)?, self.block.f(n - 1)?])
    }

    fn push(&mut self, p: [f32; 2]) -> Checked<()> {
        let n = usize::try_from(self.count).map_err(|_| Bad)?;
        self.block.set_f(n, p[0])?;
        self.block.set_f(n + 1, p[1])?;
        self.count += 2;
        Ok(())
    }
}

/// Point `i` of a path of floats.
fn at(points: &Block, i: i32) -> Checked<[f32; 2]> {
    let k = usize::try_from(i).map_err(|_| Bad)? * 2;
    Ok([points.f(k)?, points.f(k + 1)?])
}

/// : the length of a path of `count` floats, each segment's root summed into a
/// float.
fn path_length(count: i32, points: &Block) -> Checked<f32> {
    let mut total = 0.0f32;
    let mut i = 0;
    while i < count.wrapping_sub(2) {
        let k = i as usize;
        let (x0, y0, x1, y1) = (points.f(k)?, points.f(k + 1)?, points.f(k + 2)?, points.f(k + 3)?);
        let dx = w(x1) - w(x0);
        let dy = w(y1) - w(y0);
        let squared = r(dy * dy + dx * dx);
        total = r(w(sqrt_f(squared)) + w(total));
        i += 2;
    }
    Ok(total)
}

/// The points from `from` towards `to`, a unit apart from `to` back (the far one first), for
/// a segment `distance` long: what the split step queues (a block of ftol(distance) + 1
/// points), and how many it holds.
fn split_points(from: [f32; 2], to: [f32; 2], distance: f32) -> Checked<(Block, i32)> {
    let n = ftol(w(distance)).wrapping_add(1);
    let mut queue = Block::of(usize::try_from(n.wrapping_mul(2)).map_err(|_| Bad)?, 4)?;
    let (mut m, mut held, mut t) = (0usize, 0i32, distance);
    while t > 0.0 {
        queue.set_f(m, r((w(to[0]) - w(from[0])) * w(t) / w(distance) + w(from[0])))?;
        queue.set_f(m + 1, r((w(to[1]) - w(from[1])) * w(t) / w(distance) + w(from[1])))?;
        m += 2;
        held += 1;
        t = r(w(t) - 1.0);
    }
    Ok((queue, held))
}

impl<W: PathWorld> Planner<'_, W> {
    /// A direct line from `a` to `b` at height 0, for the smoothing.
    fn clear_between(&mut self, a: [f32; 2], b: [f32; 2], radius: f32, height: f32) -> Checked<bool> {
        let from: Vec3 = [a[0], a[1], 0.0];
        let to: Vec3 = [b[0], b[1], 0.0];
        Ok(self.direct_line(from, to, radius, height, None)? == 1)
    }

    /// : one smoothing pass over `count` floats. From each output point, with
    /// `shortcut` it jumps to the furthest later point a direct line reaches (trying the last
    /// then halving the jump while above 4, then one less); without, it takes the next. With
    /// `split`, a segment at least 1.1 long is walked a unit at a time instead.
    fn smooth_pass(&mut self, count: i32, points: &Block, split: bool, shortcut: bool) -> Checked<Out> {
        let radius = self.info.f(RADIUS);
        let height = self.info.f(HEIGHT);
        let total = path_length(count, points)?;
        let extra = ftol(w(total));
        let words = count.wrapping_add(extra.wrapping_mul(2));
        let mut out = Out { block: Block::of(usize::try_from(words).map_err(|_| Bad)?, 4)?, count: 0 };
        out.push(at(points, 0)?)?;
        let (mut i, mut pending) = (0i32, -1i32);
        let mut queue: Option<Block> = None;
        while i < count.wrapping_sub(1) >> 1 || pending > 0 {
            let mut step = 0;
            if shortcut {
                let mut k = (count >> 1) - (i + 1);
                while k >= 1 {
                    if self.clear_between(out.last()?, at(points, i + k)?, radius, height)? {
                        step += k;
                        k = 0;
                    }
                    if k > 4 { k >>= 1 } else { k -= 1 }
                }
            } else if pending < 1 {
                step = 1;
            }
            i += step;
            let mut next = at(points, i)?;
            if step == 0 {
                if pending < 1 {
                    i += 1;
                    next = at(points, i)?;
                } else {
                    next = at(queue.as_ref().ok_or(Bad)?, pending - 1)?;
                    pending -= 1;
                }
            } else {
                queue = None;
                pending = 0;
            }
            if split {
                let last = out.last()?;
                let d: Vec3 = [r(w(last[0]) - w(next[0])), r(w(last[1]) - w(next[1])), 0.0];
                let distance = length(d);
                if w(distance) >= SPLIT {
                    let (q, held) = split_points(last, next, distance)?;
                    pending = held;
                    if pending > 0 {
                        next = at(&q, pending - 1)?;
                        pending -= 1;
                    }
                    queue = Some(q);
                }
            }
            out.push(next)?;
        }
        Ok(out)
    }

    /// : the cut across the corner at `b` between `a` and `c`: points on each leg
    /// as far from the corner as a binary search keeps a direct line between them (half the
    /// shorter leg first), or None for a nearly straight corner or a leg under 1e-4.
    fn cut_corner(&mut self, a: [f32; 2], b: [f32; 2], c: [f32; 2], radius: f32, height: f32) -> Checked<Option<([f32; 2], [f32; 2])>> {
        let leg = |p: [f32; 2], q: [f32; 2]| {
            let (dx, dy) = (w(q[0]) - w(p[0]), w(q[1]) - w(p[1]));
            sqrt_f(r(dy * dy + dx * dx))
        };
        let second = leg(b, c);
        let first = leg(a, b);
        if first < SHORT || second < SHORT {
            return Ok(None);
        }
        let cosine = r(((w(c[0]) - w(b[0])) * (w(b[0]) - w(a[0])) + (w(c[1]) - w(b[1])) * (w(b[1]) - w(a[1]))) / (w(first) * w(second)));
        if STRAIGHT <= cosine {
            return Ok(None);
        }
        let shorter = if first > second { second } else { first };
        let (mut t, mut step) = (0.5f32, 0.25f32);
        let mut found = None;
        let mut once = true;
        while once || w(step) * w(shorter) > w(CUT_END) {
            once = false;
            let along = w(t) * w(shorter);
            let p = [r((w(a[0]) - w(b[0])) * along / w(first) + w(b[0])), r((w(a[1]) - w(b[1])) * along / w(first) + w(b[1]))];
            let q = [r((w(c[0]) - w(b[0])) * along / w(second) + w(b[0])), r((w(c[1]) - w(b[1])) * along / w(second) + w(b[1]))];
            if self.clear_between(p, q, radius, height)? {
                found = Some((p, q));
                t = r(w(t) + w(step));
            } else {
                t = r(w(t) - w(step));
            }
            step = r(w(step) / 2.0);
        }
        Ok(found)
    }

    /// : rounds each corner of the path: cut once, and the cut's own two corners
    /// cut again where they can be.
    fn round_corners(&mut self, count: i32, points: &Block) -> Checked<Out> {
        let radius = self.info.f(RADIUS);
        let height = self.info.f(HEIGHT);
        let words = usize::try_from(count.wrapping_mul(4)).map_err(|_| Bad)?;
        let mut out = Out { block: Block::of(words, 4)?, count: 0 };
        out.push(at(points, 0)?)?;
        let mut i = 2;
        while i < count.wrapping_sub(2) {
            let k = i as usize;
            let q = [points.f(k)?, points.f(k + 1)?];
            let next = [points.f(k + 2)?, points.f(k + 3)?];
            let last = out.last()?;
            match self.cut_corner(last, q, next, radius, height)? {
                Some((a, b)) => match self.cut_corner(last, a, b, radius, height)? {
                    Some((a1, a2)) => match self.cut_corner(a2, b, next, radius, height)? {
                        Some((b1, b2)) => {
                            for p in [a1, a2, b1, b2] {
                                out.push(p)?;
                            }
                        }
                        None => {
                            for p in [a1, a2, b] {
                                out.push(p)?;
                            }
                        }
                    },
                    None => match self.cut_corner(a, b, next, radius, height)? {
                        Some((b1, b2)) => {
                            for p in [a, b1, b2] {
                                out.push(p)?;
                            }
                        }
                        None => {
                            out.push(a)?;
                            out.push(b)?;
                        }
                    },
                },
                None => out.push(q)?,
            }
            i += 2;
        }
        if count > 2 {
            let k = usize::try_from(i).map_err(|_| Bad)?;
            out.push([points.f(k)?, points.f(k + 1)?])?;
        }
        Ok(out)
    }

    pub(super) fn smooth_once(&mut self) -> Checked<()> {
        if self.info.has(SMOOTH) {
            self.free_field(SMOOTH);
            self.info.set(SMOOTH_COUNT, 0);
        }
        let count = self.info.i(WAYPOINT_COUNT);
        if count == 0 {
            self.info.set(SMOOTH_COUNT, 0);
            self.info.put(SMOOTH, None);
            return Ok(());
        }
        let points = self.info.block(WAYPOINTS)?.cloned().ok_or(Bad)?;
        if self.info.u(JOINING) == 1 {
            self.copy_waypoints(count, &points)?;
            return Ok(());
        }
        let first = self.smooth_pass(count, &points, true, false)?;
        let second = self.smooth_pass(first.count, &first.block, true, true)?;
        let third = self.smooth_pass(second.count, &second.block, false, true)?;
        let rounded = self.round_corners(third.count, &third.block)?;
        self.info.put(SMOOTH, Some(rounded.block));
        self.info.set(SMOOTH_COUNT, rounded.count as u32);
        Ok(())
    }

    /// The waypoints copied into the smoothed waypoints as they are.
    fn copy_waypoints(&mut self, count: i32, points: &Block) -> Checked<()> {
        let n = usize::try_from(count).map_err(|_| Bad)?;
        let mut copy = Block::of(n, 4)?;
        copy.words.copy_from_slice(points.words.get(..n).ok_or(Bad)?);
        self.info.put(SMOOTH, Some(copy));
        self.info.set(SMOOTH_COUNT, count as u32);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn smooth_slice(&mut self, count: i32, points: &Block, out_count: &mut i32, out: &mut Option<Block>, split: bool, shortcut: bool, threshold: f32) -> Checked<bool> {
        let t0 = self.timer();
        let radius = r(w(self.info.f(RADIUS)) + w(SLACK));
        let height = self.info.f(HEIGHT);
        let total = path_length(count, points)?;
        let extra = ftol(w(total));
        let mut pending = self.info.i(PASS_PENDING);
        let mut queue = self.info.take(PASS_PENDING_POINTS)?;
        let mut i = self.info.i(PASS_INDEX);
        let mut o = match out.take() {
            Some(block) => Out { block, count: *out_count },
            None => {
                let words = count.wrapping_add(extra.wrapping_mul(2));
                let mut fresh = Out { block: Block::of(usize::try_from(words).map_err(|_| Bad)?, 4)?, count: 0 };
                fresh.push(at(points, i)?)?;
                fresh
            }
        };
        let slice = self.world.smoothing_slice() as i64 as u64;
        let finished = loop {
            if !(i < count.wrapping_sub(1) >> 1 || pending > 0) {
                break true;
            }
            let mut step = 0;
            if shortcut {
                let mut k = (count >> 1) - (i + 1);
                while k >= 1 {
                    let clear = self.clear_between(o.last()?, at(points, i + k)?, radius, height)?;
                    self.effects.push(Effect::DebugCleared);
                    if clear {
                        step += k;
                        k = 0;
                    }
                    if k > 4 { k >>= 1 } else { k -= 1 }
                }
            } else if pending < 1 {
                step = 1;
            }
            i += step;
            let mut next = at(points, i)?;
            if step == 0 {
                if pending < 1 {
                    i += 1;
                    next = at(points, i)?;
                } else {
                    next = at(queue.as_ref().ok_or(Bad)?, pending - 1)?;
                    pending -= 1;
                }
            } else {
                let q = queue.take();
                self.free(q);
                pending = 0;
            }
            if split {
                let last = o.last()?;
                let d: Vec3 = [r(w(last[0]) - w(next[0])), r(w(last[1]) - w(next[1])), 0.0];
                let distance = length(d);
                if threshold <= distance {
                    let q = queue.take();
                    self.free(q);
                    let (q, held) = split_points(last, next, distance)?;
                    pending = held;
                    if pending > 0 {
                        next = at(&q, pending - 1)?;
                        pending -= 1;
                    }
                    queue = Some(q);
                }
            }
            o.push(next)?;
            if self.timer().wrapping_sub(t0) > slice {
                break false;
            }
        };
        *out_count = o.count;
        *out = Some(o.block);
        if finished {
            let q = queue.take();
            self.free(q);
            self.info.set(PASS_PENDING, u32::MAX);
            self.info.set(PASS_INDEX, 0);
            self.info.put(PASS_PENDING_POINTS, None);
            Ok(false)
        } else {
            self.info.put(PASS_PENDING_POINTS, queue);
            self.info.set(PASS_PENDING, pending as u32);
            self.info.set(PASS_INDEX, i as u32);
            Ok(true)
        }
    }

    fn clear_pass(&mut self, field: usize, count: usize) {
        if self.info.has(field) {
            self.info.set(count, 0);
            self.free_field(field);
        }
    }

    /// One sliced pass from the pass buffer in `input` (or the waypoints) into the one in
    /// `output`, both kept in the request ( and the like store the same block
    /// back). True while unfinished.
    #[allow(clippy::too_many_arguments)]
    fn sliced_pass(&mut self, input: Option<(usize, usize)>, output: (usize, usize), split: bool, shortcut: bool, threshold: f32) -> Checked<bool> {
        let (count, points) = match input {
            Some((field, count)) => (self.info.i(count), self.info.block(field)?.cloned().ok_or(Bad)?),
            None => (self.info.i(WAYPOINT_COUNT), self.info.block(WAYPOINTS)?.cloned().ok_or(Bad)?),
        };
        let mut out_count = self.info.i(output.1);
        let mut out = self.info.take(output.0)?;
        let busy = self.smooth_slice(count, &points, &mut out_count, &mut out, split, shortcut, threshold);
        self.info.put(output.0, out);
        self.info.set(output.1, out_count as u32);
        busy
    }

    /// : the three sliced passes by the smoothing state. True
    /// while unfinished.
    fn smooth_passes_sliced(&mut self) -> Checked<bool> {
        if self.info.u(SMOOTH_STATE) == 2 {
            if self.sliced_pass(None, (PASS1, PASS1_COUNT), true, false, SPLIT_FIRST)? {
                return Ok(true);
            }
            self.info.set(PASS_PENDING, u32::MAX);
            self.info.set(PASS_INDEX, 0);
            self.info.set(SMOOTH_STATE, 3);
        }
        if self.info.u(SMOOTH_STATE) == 3 {
            if self.sliced_pass(Some((PASS1, PASS1_COUNT)), (PASS2, PASS2_COUNT), true, true, SPLIT_LATER)? {
                return Ok(true);
            }
            self.info.set(PASS_PENDING, u32::MAX);
            self.info.set(PASS_INDEX, 0);
            self.info.set(SMOOTH_STATE, 4);
        }
        if self.info.u(SMOOTH_STATE) == 4 && self.sliced_pass(Some((PASS2, PASS2_COUNT)), (PASS3, PASS3_COUNT), false, true, SPLIT_LATER)? {
            return Ok(true);
        }
        self.clear_pass(PASS1, PASS1_COUNT);
        self.clear_pass(PASS2, PASS2_COUNT);
        Ok(false)
    }

    /// : the waypoints smoothed into / a slice at a time. State 1 starts
    /// it (or, while joining, copies the waypoints); then the sliced passes, and at the end the
    /// corners rounded. True while unfinished.
    pub(super) fn smooth_step(&mut self) -> Checked<bool> {
        let count = self.info.i(WAYPOINT_COUNT);
        if count == 0 {
            self.info.set(SMOOTH_COUNT, 0);
            self.info.put(SMOOTH, None);
            return Ok(false);
        }
        if self.info.u(SMOOTH_STATE) == 1 {
            if self.info.has(SMOOTH) {
                self.free_field(SMOOTH);
                self.info.set(SMOOTH_COUNT, 0);
            }
            if self.info.u(JOINING) == 1 {
                let points = self.info.block(WAYPOINTS)?.cloned().ok_or(Bad)?;
                self.copy_waypoints(count, &points)?;
                return Ok(false);
            }
            self.info.set(PASS_PENDING, u32::MAX);
            self.info.set(PASS_INDEX, 0);
            self.info.set(SMOOTH_STATE, 2);
            self.clear_pass(PASS1, PASS1_COUNT);
            self.clear_pass(PASS2, PASS2_COUNT);
            self.clear_pass(PASS3, PASS3_COUNT);
        }
        if self.smooth_passes_sliced()? {
            return Ok(true);
        }
        let third_count = self.info.i(PASS3_COUNT);
        let third = self.info.block(PASS3)?.cloned().ok_or(Bad)?;
        let rounded = self.round_corners(third_count, &third)?;
        self.info.put(SMOOTH, Some(rounded.block));
        self.info.set(SMOOTH_COUNT, rounded.count as u32);
        self.info.set(PASS3_COUNT, 0);
        self.clear_pass(PASS3, PASS3_COUNT);
        Ok(false)
    }
}
