//! - The blocker gets a hexagon: its first corner `r / cos 30` straight back
//! along the walker's facing, the others turned by -60 degrees about z each (the engine's
//! quaternion rotation, every product stored), every corner after the first dropped onto the
//! module's walkmesh (CServerExoApp::ComputeHeight).
//! - The better one (clear, then blocked by a creature, then blocked otherwise; the first on a
//! tie) is spliced into the path in place of the part inside.
//!
//! The k_def_pathfail01 script runs on the walker when the blocker is hostile to it (and the
//! walk gives up if the walker's is set after it), when no dispatched will do, and when the
//! chosen one is blocked by a hostile creature. Scripts are the caller's: the work is split at
//! them (`avoid_begin`, then `avoid_detour`), and the caller runs a script where the answer says
//! so, after writing the state back.

use tsl_formats::bwm::Vec3;

use super::field::*;
use super::{Block, PathWorld, Planner};
use crate::collision::WalkHitInfo;
use crate::geometry::{add, dot, normalize, r, segments_cross, sub, w};
use crate::mesh::{Bad, Checked};
use crate::safe::NO_OBJECT;

pub const AVOID_SIZE: usize = 0x74;
pub const AVOID_WORDS: usize = AVOID_SIZE / 4;

/// The CAvoidCreature's fields (offsets).
pub mod avoid_field {
    pub const BACKWARDS: usize = 0x00;
    pub const CORNERS: usize = 0x04;
    pub const ENTRY_SEGMENT: usize = 0x4c;
    pub const ENTRY_SIDE: usize = 0x50;
    pub const ENTRY_POINT: usize = 0x54;
    pub const EXIT_SEGMENT: usize = 0x60;
    pub const EXIT_SIDE: usize = 0x64;
    pub const EXIT_POINT: usize = 0x68;
}
use avoid_field::*;

/// The CPathfindInformation fields PlotPathAroundCreature writes beyond the path.
pub mod avoid_info {
    /// The walk's index into the smoothed path (floats).
    pub const WALK_INDEX: usize = 0x9c;
    /// The way round last taken (the caller copies the record's +0 from here and back).
    pub const WAY_ROUND: usize = 0x244;
    /// The blocker avoided, and where it stood.
    pub const AVOIDED: usize = 0x254;
    pub const AVOIDED_AT: usize = 0x258;
    /// The hostile creature the walker's path-fail script was run for (OBJECT_INVALID: none).
    pub const PATH_FAILED_ON: usize = 0x264;
}
use avoid_info::*;

/// The path-fail script the engine runs on the walker.
pub const PATH_FAIL_SCRIPT: &[u8] = b"k_def_pathfail01";
/// cos 30 degrees, the constant at (a float widened).
const COS_30: f32 = 0.866025;
/// The quaternion of -60 degrees about z, as Quaternion::Quaternion((0, 0, 1), -1.0472) builds
/// it (w = cos, x y z = the axis times sin, each stored; the angle is the float 0xbf860a92).
const TURN_W: u32 = 0x3f5d_b3d7;
const TURN_Z: u32 = 0xbf00_0000;
/// A path point this close (squared) to a corner counts as on it (the double at, a
/// float widened).
const NEAR: f32 = 0.001;

/// GetReputation below this: hostile.
const HOSTILE_BELOW: i32 = 11;

/// What PlotPathAroundCreature asks of the world beyond the pathfinder's.
pub trait AvoidWorld: PathWorld {
    /// CSWSObject::GetReputation(the creature `of`, toward `toward`, 0).
    fn reputation(&mut self, of: u32, toward: u32) -> Checked<i32>;
    /// CServerExoApp::ComputeHeight(point, 1): the module's area's walkmesh height under the
    /// point (CSWSArea::ComputeHeight on the face found), 0 without a module or area.
    fn module_height(&mut self, point: Vec3) -> Checked<f32>;
}

/// The call: the walker (param 1, a creature) and the creature in its way (param 2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Avoiding {
    /// The walker's id (+4) and facing.
    pub walker: u32,
    pub facing: Vec3,
    /// The blocker's id (+4), position and its CPathfindInformation's personal space.
    pub blocker: u32,
    pub blocker_position: Vec3,
    pub blocker_space: f32,
    /// The slack added to both personal spaces.
    pub slack: f32,
    /// : set, a rotation by a quaternion whose w is 1 or -1 is skipped.
    pub skip_identity: bool,
}

/// CAvoidCreature, as words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AvoidRecord {
    pub words: [u32; AVOID_WORDS],
}

impl AvoidRecord {
    pub fn u(&self, offset: usize) -> u32 {
        self.words[offset / 4]
    }

    pub fn i(&self, offset: usize) -> i32 {
        self.u(offset) as i32
    }

    pub fn v(&self, offset: usize) -> Vec3 {
        std::array::from_fn(|k| f32::from_bits(self.u(offset + 4 * k)))
    }

    pub fn set(&mut self, offset: usize, value: u32) {
        self.words[offset / 4] = value;
    }

    pub fn set_v(&mut self, offset: usize, v: Vec3) {
        for (k, c) in v.into_iter().enumerate() {
            self.set(offset + 4 * k, c.to_bits());
        }
    }

    /// Corner `k` (0..6).
    fn corner(&self, k: i32) -> Checked<Vec3> {
        if !(0..6).contains(&k) {
            return Err(Bad);
        }
        Ok(self.v(CORNERS + 12 * k as usize))
    }

    fn corners(&self) -> [Vec3; 6] {
        std::array::from_fn(|k| self.v(CORNERS + 12 * k))
    }

    /// Constructs a fresh `AvoidRecord` (used by WalkUpdateLocationDistance for its local record).
    pub fn new() -> AvoidRecord {
        let mut record = AvoidRecord { words: [0; AVOID_WORDS] };
        record.construct();
        record
    }

    /// The constructor in place: the six corners (`fldz; fstp` each, from +4 in steps of 12 while
    /// the count of 6 stays at or above 0 after its decrement) and the two crossing points (
    /// ) zeroed, +0 = 0, then Reset, which writes every word but +0 again: all zeros but the
    /// crossings' segments and sides (-1).
    pub fn construct(&mut self) {
        for k in 0..6 {
            self.set_v(CORNERS + 12 * k, [0.0; 3]);
        }
        self.set_v(ENTRY_POINT, [0.0; 3]);
        self.set_v(EXIT_POINT, [0.0; 3]);
        self.set(BACKWARDS, 0);
        self.reset();
    }

    /// CAvoidCreature::Reset: the corners zeroed, no crossings (+0 kept).
    pub fn reset(&mut self) {
        for offset in (CORNERS..ENTRY_SEGMENT).step_by(4) {
            self.set(offset, 0);
        }
        for offset in [ENTRY_SEGMENT, ENTRY_SIDE, EXIT_SEGMENT, EXIT_SIDE] {
            self.set(offset, u32::MAX);
        }
        self.set_v(ENTRY_POINT, [0.0; 3]);
        self.set_v(EXIT_POINT, [0.0; 3]);
    }
}

impl Default for AvoidRecord {
    fn default() -> AvoidRecord {
        AvoidRecord::new()
    }
}

/// What `avoid_begin` leaves: whether the blocker is hostile (the walker's path-fail script
/// runs now; if the walker's is set after it, the answer is 0 and nothing more happens).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvoidBegin {
    Hostile,
    Calm,
}

/// What `avoid_detour` leaves: the answer (1 the path goes round, 0 no way round, -2 the path
/// ends inside the hexagon) and whether the path-fail script runs last (after the state is
/// written back).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvoidEnd {
    pub code: i32,
    pub path_fail: bool,
}

/// The engine's quaternion rotation of `v` (the inline expansion in : the
/// products of the quaternion's components stored, the sums on the FPU).
fn turn(v: Vec3) -> Vec3 {
    let (qw, qx, qy, qz) = (f32::from_bits(TURN_W), -0.0f32, -0.0f32, f32::from_bits(TURN_Z));
    let p = |a: f32, b: f32| r(w(a) * w(b));
    let (xx, yy, zz) = (p(qx, qx), p(qy, qy), p(qz, qz));
    let (xy, xz, xw) = (p(qx, qy), p(qx, qz), p(qx, qw));
    let (yz, yw, zw) = (p(qy, qz), p(qy, qw), p(qz, qw));
    let (vx, vy, vz) = (w(v[0]), w(v[1]), w(v[2]));
    let x = vz * ((w(yw) + w(xz)) * 2.0) + (vy * ((w(xy) - w(zw)) * 2.0) + vx * (1.0 - (w(zz) + w(yy)) * 2.0));
    let y = vz * ((w(yz) - w(xw)) * 2.0) + (vy * (1.0 - (w(zz) + w(xx)) * 2.0) + vx * ((w(zw) + w(xy)) * 2.0));
    let z = vz * (1.0 - (w(yy) + w(xx)) * 2.0) + (vy * ((w(xw) + w(yz)) * 2.0) + vx * ((w(xz) - w(yw)) * 2.0));
    [r(x), r(y), r(z)]
}

/// : whether the point is inside the hexagon (on the inner side of every side:
/// the side crossed with up and negated, and the direction to the point, both normalized
/// make a dot of at least 0; NaN counts as inside).
pub fn inside(corners: &[Vec3; 6], point: Vec3) -> bool {
    for k in 0..6 {
        let e = sub(corners[(k + 1) % 6], corners[k]);
        let (ux, uy, uz) = (0.0f64, 0.0f64, 1.0f64);
        let cross = [r(w(e[2]) * uy - w(e[1]) * uz), r(w(e[0]) * uz - w(e[2]) * ux), r(w(e[1]) * ux - w(e[0]) * uy)];
        let inward = normalize([-cross[0], -cross[1], -cross[2]]);
        let to = normalize(sub(point, corners[k]));
        if w(dot(inward, to)) < 0.0 {
            return false;
        }
    }
    true
}

/// : the corner nearest the point (squared distance; the first of equals), -1 if
/// every distance is NaN.
pub fn nearest_corner(corners: &[Vec3; 6], point: Vec3) -> i32 {
    let mut best = f32::MAX;
    let mut index = -1;
    for (k, &c) in corners.iter().enumerate() {
        let d = sub(c, point);
        let dd = dot(d, d);
        if w(dd) < w(best) {
            index = k as i32;
            best = dd;
        }
    }
    index
}

/// : the dispatched the record's
/// way round gives: the entry and exit points alone when they are on the same side; else the
/// entry, the corners on the way, the exit.
pub fn detour(record: &AvoidRecord) -> Checked<Vec<Vec3>> {
    let (entry, exit) = (record.i(ENTRY_SIDE), record.i(EXIT_SIDE));
    if entry == exit {
        return Ok(vec![record.v(ENTRY_POINT), record.v(EXIT_POINT)]);
    }
    if !(0..6).contains(&entry) || !(0..6).contains(&exit) {
        return Err(Bad);
    }
    let mut out = vec![record.v(ENTRY_POINT)];
    if record.u(BACKWARDS) == 0 {
        let mut k = (entry + 1) % 6;
        out.push(record.corner(k)?);
        while k != exit {
            k = (k + 1) % 6;
            out.push(record.corner(k)?);
        }
    } else {
        let mut k = entry;
        out.push(record.corner(k)?);
        let stop = (exit + 1) % 6;
        while k != stop {
            k = (k - 1) % 6;
            if k < 0 {
                k = 5;
            }
            out.push(record.corner(k)?);
        }
    }
    out.push(record.v(EXIT_POINT));
    // The engine gathers them in a local of 10 points.
    if out.len() > 10 {
        return Err(Bad);
    }
    Ok(out)
}

/// : the smoothed path with the dispatched in place of its part inside: the points
/// before the entry's segment, the dispatched's x and y, then the points from the exit's segment
/// on (past it when both are the same). The new float count, as the engine sizes it; Bad where
/// what it copies doesn't fill exactly that (the engine would leave heap garbage or write past
/// its block).
pub fn splice(path: &[u32], count: i32, entry: i32, exit: i32, detour: &[Vec3]) -> Checked<(Vec<u32>, i32)> {
    let n = detour.len() as i32;
    let new_count = if entry != exit {
        count.wrapping_add(exit.wrapping_sub(entry).wrapping_mul(-2)).wrapping_add(n.wrapping_mul(2))
    } else {
        count.wrapping_sub(2).wrapping_add(n.wrapping_mul(2))
    };
    let same = i32::from(entry == exit);
    let word = |i: i32| -> Checked<u32> { usize::try_from(i).ok().and_then(|i| path.get(i)).copied().ok_or(Bad) };
    let mut out = Vec::new();
    for i in 0..entry.max(0) {
        out.push(word(2 * i)?);
        out.push(word(2 * i + 1)?);
    }
    for p in detour {
        out.push(p[0].to_bits());
        out.push(p[1].to_bits());
    }
    let mut i = exit.wrapping_add(same);
    while i < count / 2 {
        out.push(word(2 * i)?);
        out.push(word(2 * i + 1)?);
        i += 1;
    }
    if new_count <= 0 || out.len() != new_count as usize {
        return Err(Bad);
    }
    Ok((out, new_count))
}

impl<W: AvoidWorld> Planner<'_, W> {
    /// The smoothed path's floats (as bits), `count` of them.
    fn smoothed(&mut self) -> Checked<Vec<u32>> {
        let count = usize::try_from(self.info.i(SMOOTH_COUNT)).map_err(|_| Bad)?;
        let block = self.info.block(SMOOTH)?.ok_or(Bad)?;
        block.words.get(..count).map(<[u32]>::to_vec).ok_or(Bad)
    }

    /// PlotPathAroundCreature up to its first script: the avoided blocker and where it stands
    /// written, the smoothed path read (the engine reads every float of it
    /// for its debug display), and the blocker's GetReputation toward the walker. Hostile: the
    /// blocker is named and the walker's path-fail script runs next.
    pub fn avoid_begin(&mut self, a: &Avoiding) -> Checked<AvoidBegin> {
        self.info.set(AVOIDED, a.blocker);
        if a.blocker == NO_OBJECT {
            self.info.set_v(AVOIDED_AT, [0.0; 3]);
        }
        self.info.set_v(AVOIDED_AT, a.blocker_position);
        // Read for nothing (the engine keeps the last x and y), but it has to be readable.
        if self.info.i(SMOOTH_COUNT) > 0 {
            self.smoothed()?;
        }
        if self.world.reputation(a.blocker, a.walker)? < HOSTILE_BELOW {
            self.info.set(PATH_FAILED_ON, a.blocker);
            return Ok(AvoidBegin::Hostile);
        }
        Ok(AvoidBegin::Calm)
    }

    /// : the hexagon around the blocker, `radius` its inradius (the record reset
    /// first).
    fn hexagon(&mut self, record: &mut AvoidRecord, a: &Avoiding, radius: f32) -> Checked<()> {
        record.reset();
        let back = [r(-w(a.facing[0])), r(-w(a.facing[1])), r(-w(a.facing[2]))];
        let unit = normalize(back);
        let reach = r(w(radius) / w(COS_30));
        let mut v = unit.map(|c| r(w(c) * w(reach)));
        record.set_v(CORNERS, add(a.blocker_position, v));
        let identity = f32::from_bits(TURN_W) == 1.0 || f32::from_bits(TURN_W) == -1.0;
        for k in 1..6 {
            if !(a.skip_identity && identity) {
                v = turn(v);
            }
            let mut p = add(a.blocker_position, v);
            p[2] = self.world.module_height(p)?;
            record.set_v(CORNERS + 12 * k, p);
        }
        Ok(())
    }

    /// : where the smoothed path enters and leaves the hexagon, into the record.
    /// Whether both were found.
    fn crossings(&mut self, record: &mut AvoidRecord) -> Checked<bool> {
        if !self.info.has(SMOOTH) || self.info.i(SMOOTH_COUNT) == 0 {
            return Ok(false);
        }
        let path = self.smoothed()?;
        let count = self.info.i(SMOOTH_COUNT);
        let f = |i: i32| -> Checked<f32> { usize::try_from(i).ok().and_then(|i| path.get(i)).map(|&b| f32::from_bits(b)).ok_or(Bad) };
        let corners = record.corners();
        let mut found = 0i32;
        let mut prev: Vec3 = [f(0)?, f(1)?, 0.0];
        let mut segment = 2;
        while segment < count {
            let cur: Vec3 = [f(segment)?, f(segment + 1)?, 0.0];
            let index = segment / 2;
            for k in 0..6 {
                let (c0, c1) = (corners[k], corners[(k + 1) % 6]);
                let near = |p: Vec3, c: Vec3| {
                    let d = sub(p, c);
                    w(dot(d, d)) < w(NEAR)
                };
                let (pa, pb, ca, cb) = (near(prev, c0), near(prev, c1), near(cur, c0), near(cur, c1));
                if i32::from(pa) + i32::from(pb) + i32::from(ca) + i32::from(cb) >= 2 {
                    if found == 0 && (pa || pb) {
                        record.set(EXIT_SIDE, k as u32);
                        record.set(EXIT_SEGMENT, index as u32);
                        record.set_v(EXIT_POINT, prev);
                        found += 1;
                    }
                    if ca || cb {
                        record.set(EXIT_SIDE, k as u32);
                        record.set(EXIT_SEGMENT, index as u32);
                        record.set_v(EXIT_POINT, cur);
                        found += 1;
                    }
                }
                let (hit, at, z) = segments_cross(prev, cur, c0, c1);
                if hit {
                    let point = [at[0], at[1], z.ok_or(Bad)?];
                    if found == 0 {
                        record.set(EXIT_SIDE, k as u32);
                        record.set(EXIT_SEGMENT, index as u32);
                        record.set_v(EXIT_POINT, point);
                        found += 1;
                        break;
                    }
                    if found >= 1 {
                        record.set(ENTRY_SIDE, record.u(EXIT_SIDE));
                        record.set(ENTRY_SEGMENT, record.u(EXIT_SEGMENT));
                        record.set_v(ENTRY_POINT, record.v(EXIT_POINT));
                        record.set(EXIT_SIDE, k as u32);
                        record.set(EXIT_SEGMENT, index as u32);
                        record.set_v(EXIT_POINT, point);
                        found += 1;
                        break;
                    }
                }
            }
            prev = cur;
            segment += 2;
        }
        if record.i(ENTRY_SIDE) == -1 && record.i(EXIT_SIDE) == -1 {
            return Ok(false);
        }
        if record.i(ENTRY_SIDE) == -1 {
            let n = self.info.i(WALK_INDEX);
            let y_at = if n.wrapping_sub(1) < 1 { 1 } else { n.wrapping_sub(1) };
            let x_at = if n.wrapping_sub(2) < 0 { 0 } else { n.wrapping_sub(2) };
            let side = nearest_corner(&corners, [f(x_at)?, f(y_at)?, 0.0]);
            record.set(ENTRY_SIDE, side as u32);
            let half = n.wrapping_sub(2) / 2;
            record.set(ENTRY_SEGMENT, if half < 1 { 0 } else { half } as u32);
            record.set_v(ENTRY_POINT, record.corner(side)?);
            found += 1;
        }
        if record.i(EXIT_SIDE) == -1 {
            let side = nearest_corner(&corners, [f(count.wrapping_sub(2))?, f(count.wrapping_sub(1))?, 0.0]);
            record.set(EXIT_SIDE, side as u32);
            record.set(EXIT_SEGMENT, (count / 2) as u32);
            record.set_v(EXIT_POINT, record.corner(side)?);
            found += 1;
        }
        Ok(found >= 2)
    }

    /// / : the dispatched walked leg by leg with
    /// CServerExoApp::TestDirectLine for the walker (its radius and height, a hit report): clear
    /// or the creature in the way of the first leg that isn't (OBJECT_INVALID when something
    /// else is). A walker GetCreatureByGameObjectID doesn't find fails every leg.
    fn detour_clear(&mut self, walker: u32, points: &[Vec3]) -> Checked<(bool, u32)> {
        for leg in points.windows(2) {
            // looks the walker up by its id, CServerExoApp::TestDirectLine by
            // ClientToServerObjectId of it (the same for a server id).
            if walker & 0x8000_0000 != 0 && walker != NO_OBJECT {
                return Err(Bad);
            }
            if self.world.creature_radius(walker).is_none() {
                return Ok((false, NO_OBJECT));
            }
            self.area.walker_set = true;
            let (radius, height) = (self.info.f(RADIUS), self.info.f(HEIGHT));
            let mut report = WalkHitInfo::new();
            match self.direct_line(leg[0], leg[1], radius, height, Some(&mut report))? {
                1 => {}
                -3 => return Ok((false, report.object)),
                _ => return Ok((false, NO_OBJECT)),
            }
        }
        Ok((true, NO_OBJECT))
    }

    /// PlotPathAroundCreature after its first script: the hexagon, the crossings, the two
    /// dispatched tested, the better one spliced into the path (and the walk index pulled back to
    /// its entry), the record's way round flipped; the path-fail script last when no dispatched will
    /// do or a hostile creature blocks the chosen one.
    pub fn avoid_detour(&mut self, record: &mut AvoidRecord, a: &Avoiding) -> Checked<AvoidEnd> {
        let walker_space = self.info.f(PERSONAL_SPACE);
        let radius = r(w(r(w(a.blocker_space) + w(walker_space))) + w(a.slack));
        self.hexagon(record, a, radius)?;
        let path = self.smoothed()?;
        let count = self.info.i(SMOOTH_COUNT);
        let f = |i: i32| -> Checked<f32> { usize::try_from(i).ok().and_then(|i| path.get(i)).map(|&b| f32::from_bits(b)).ok_or(Bad) };
        let corners = record.corners();
        // The path's first point is tested too, for nothing.
        let _ = inside(&corners, [f(0)?, f(1)?, 0.0]);
        let last = [f(count.wrapping_sub(2))?, f(count.wrapping_sub(1))?, 0.0];
        if inside(&corners, last) {
            return Ok(AvoidEnd { code: -2, path_fail: false });
        }
        if !self.crossings(record)? {
            return Ok(AvoidEnd { code: 0, path_fail: false });
        }
        let first = detour(record)?;
        let (first_clear, first_blocker) = self.detour_clear(a.walker, &first)?;
        record.set(BACKWARDS, u32::from(record.u(BACKWARDS) == 0));
        let second = detour(record)?;
        let (second_clear, second_blocker) = self.detour_clear(a.walker, &second)?;
        let score = |clear: bool, blocker: u32| if clear { 2 } else if blocker != NO_OBJECT { 1 } else { 0 };
        let (s1, s2) = (score(first_clear, first_blocker), score(second_clear, second_blocker));
        let choice = if s1 < s2 { if s2 > 0 { 2 } else { 0 } } else if s1 > 0 { 1 } else { 0 };
        let (points, blocker) = match choice {
            1 => (first, first_blocker),
            2 => (second, second_blocker),
            _ => {
                self.info.set(PATH_FAILED_ON, NO_OBJECT);
                return Ok(AvoidEnd { code: 0, path_fail: true });
            }
        };
        let (entry, exit) = (record.i(ENTRY_SEGMENT), record.i(EXIT_SEGMENT));
        let (words, new_count) = splice(&path, count, entry, exit, &points)?;
        if let Some(old) = self.info.release(SMOOTH) {
            self.freed.push(old);
        }
        self.info.put(SMOOTH, Some(Block { at: None, words }));
        self.info.set(SMOOTH_COUNT, new_count as u32);
        let twice = entry.wrapping_shl(1);
        if twice < self.info.i(WALK_INDEX) {
            self.info.set(WALK_INDEX, if twice < 0 { 0 } else { twice } as u32);
        }
        let mut path_fail = false;
        if blocker != NO_OBJECT && self.world.creature_radius(blocker).is_some() && self.world.reputation(blocker, a.walker)? < HOSTILE_BELOW {
            self.info.set(PATH_FAILED_ON, blocker);
            path_fail = true;
        }
        Ok(AvoidEnd { code: 1, path_fail })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hexagon() -> [Vec3; 6] {
        // Circumradius 1 around the origin, first corner at -x, turning clockwise.
        std::array::from_fn(|k| {
            let angle = std::f32::consts::PI - k as f32 * std::f32::consts::FRAC_PI_3;
            [angle.cos(), angle.sin(), 0.0]
        })
    }

    fn record(corners: [Vec3; 6]) -> AvoidRecord {
        let mut r = AvoidRecord { words: [0; AVOID_WORDS] };
        r.reset();
        for (k, c) in corners.into_iter().enumerate() {
            r.set_v(CORNERS + 12 * k, c);
        }
        r
    }

    #[test]
    fn the_constructor_and_reset_write_every_word() {
        let dirty = AvoidRecord { words: std::array::from_fn(|i| 0x9e37_79b9u32.wrapping_mul(i as u32 + 1)) };
        let expect = |first: u32| {
            let mut w = [0u32; AVOID_WORDS];
            w[0] = first;
            for offset in [0x4c, 0x50, 0x60, 0x64] {
                w[offset / 4] = u32::MAX;
            }
            w
        };
        let mut r = dirty;
        r.construct();
        assert_eq!(r.words, expect(0));
        assert_eq!(AvoidRecord::new().words, expect(0));
        let mut r = dirty;
        r.reset();
        assert_eq!(r.words, expect(dirty.words[0]));
    }

    #[test]
    fn the_turn_is_sixty_degrees_clockwise() {
        let v = turn([1.0, 0.0, 0.0]);
        assert!((v[0] - 0.5).abs() < 1e-6 && (v[1] + 0.866_025_4).abs() < 1e-6 && v[2] == 0.0, "{v:?}");
    }

    #[test]
    fn inside_and_nearest() {
        let h = hexagon();
        assert!(inside(&h, [0.0, 0.0, 0.0]));
        assert!(!inside(&h, [2.0, 0.0, 0.0]));
        assert_eq!(nearest_corner(&h, [-0.9, 0.1, 0.0]), 0);
        assert_eq!(nearest_corner(&h, [f32::NAN, 0.0, 0.0]), -1);
    }

    #[test]
    fn detours_go_both_ways_round() {
        let mut r = record(hexagon());
        r.set(ENTRY_SIDE, 0);
        r.set(EXIT_SIDE, 2);
        let forwards = detour(&r).unwrap();
        r.set(BACKWARDS, 1);
        let backwards = detour(&r).unwrap();
        assert_eq!((forwards.len(), backwards.len()), (4, 6));
        r.set(EXIT_SIDE, 7);
        assert_eq!(detour(&r), Err(Bad));
    }

    #[test]
    fn splices_must_fill_the_block() {
        let path: Vec<u32> = [0.0f32, 0.0, 1.0, 0.0, 2.0, 0.0, 3.0, 0.0].iter().map(|f| f.to_bits()).collect();
        let detour = [[1.5f32, 1.0, 0.0], [2.5, 1.0, 0.0]];
        let (out, n) = splice(&path, 8, 1, 3, &detour).unwrap();
        assert_eq!(n, 8);
        assert_eq!(out.len(), 8);
        assert_eq!(f32::from_bits(out[2]), 1.5);
        // An odd float count: the engine's count and its copies disagree.
        assert_eq!(splice(&path, 7, 1, 3, &detour), Err(Bad));
    }
}
