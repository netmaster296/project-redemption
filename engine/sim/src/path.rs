//! Path requests: the server's pathfinder (tsl-walkmesh's `pathfind`, with the
//! path-point and grid searches and the smoothing, checked step by step against the game's by
//! walkmesh-reference and in the game by the runtime) over a tsl-sim area: its rooms, its objects
//! (the x-sorted list and its creatures, the doors' and placeables' boxes and walkmeshes) and
//! its path points.
//!
//! The game keeps a request in the creature's CPathfindInformation and serves it a step at a
//! time, each step with a budget of the high-resolution timer (1000
//! microseconds, from CSWSCreature::AIActionMoveToPoint through ). The planner
//! reads the timer at fixed checkpoints (after each round of a search, between smoothing
//! passes) and stops when the budget is spent; where a step stops changes the outcome (a
//! resumed search skips a bound, its tables carry over). Real time would make the simulation
//! depend on the machine, so here the timer is a `Clock` that advances by a fixed `tick` at
//! every reading: a step's budget is a number of the planner's own checkpoints, the same on
//! every run. With the same clock the game's code gives the same answers (walkmesh-reference
//! feeds its this clock and compares); what differs from the game is only where
//! a step stops, which there depends on how fast the machine is. The DLL keeps the game's
//! timer.

use std::collections::BTreeMap;

use tsl_walkmesh::pathfind::{AreaScratch, Blocker, Effect, Outcome, PathInfo, PathPoint, PathWorld, Planner, Reach, field, ftol};
use tsl_walkmesh::{Checked, Vec3, Walker};
use tsl_world::gff::Reader;
use tsl_world::object::ObjectId;

use crate::area::{Area, Thing, Walkmesh};

/// OBJECT_INVALID.
const INVALID: u32 = 0x7f00_0000;
/// : the budget AIActionMoveToPoint gives each step (microseconds).
pub const STEP_BUDGET: u64 = 1000;
/// fails a request still searching after this many steps.
pub const MAX_STEPS: usize = 100;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathPoints {
    pub points: Vec<PathPoint>,
    pub connections: Vec<u32>,
}

impl PathPoints {
    /// CSWSArea::LoadPathPoints on the area's.pth: Path_Points' structs of id 2
    /// (X, Y, Conections, First_Conection; missing fields 0), then Path_Conections' of id 3
    /// (Destination). A Path_Points list with no entries ends the load (no connections read).
    /// An entry of another struct id keeps whatever allocator left (0 here).
    pub fn load(gff: &impl Reader) -> PathPoints {
        let data = tsl_world::path_points::load_path_points(gff);
        let point = |p: Option<[u32; 4]>| {
            let [x, y, count, first] = p.unwrap_or([0; 4]);
            PathPoint { x: f32::from_bits(x), y: f32::from_bits(y), count, first }
        };
        PathPoints { points: data.points.into_iter().map(point).collect(), connections: data.connections.into_iter().map(|c| c.unwrap_or(0)).collect() }
    }

    /// From the .pth file's bytes (None: not a GFF).
    pub fn parse(pth: &[u8]) -> Option<PathPoints> {
        Some(PathPoints::load(&tsl_world::gff::File::new(pth)?))
    }
}

/// The timer the planner reads: each reading returns `time` and moves it on by `tick`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub time: u64,
    pub tick: u64,
}

impl Clock {
    /// One checkpoint is 100 timer units: a step with the game's 1000 gets about ten.
    pub const TICK: u64 = 100;

    pub fn new() -> Clock {
        Clock { time: 0, tick: Clock::TICK }
    }

    pub fn read(&mut self) -> u64 {
        let t = self.time;
        self.time = self.time.wrapping_add(self.tick);
        t
    }
}

impl Default for Clock {
    fn default() -> Clock {
        Clock::new()
    }
}

/// A creature's path request: its CPathfindInformation.
#[derive(Clone, Debug, PartialEq)]
pub struct PathRequest {
    pub info: PathInfo,
}

/// The CPathfindInformation fields CPathfindInformation's constructor and its
/// reset set, (offset, value); everything else starts as zeros here (heap
/// garbage in the game, which the planner never reads before writing).
const CONSTRUCTED: &[(usize, u32)] = &[
    (0x34, INVALID),
    (0x04, 0x3f19_999a),
    (0x08, 0x3f19_999a),
    (0x10, 0x3f19_999a),
    (0x14, 0x3f00_0000),
    (0x2c, INVALID),
    (0x30, INVALID),
    (0x88, 1),
    (0xbc, INVALID),
    (0x114, 0x3f80_0000),
    (0x164, 0x442f_0000),
    (0x190, 700),
    (0x1d4, 0x47c3_5000),
    (0x1a4, u32::MAX),
    (0x1a8, u32::MAX),
    (0x1e0, 1),
    (0x254, INVALID),
    (0x264, INVALID),
    (0x38, INVALID),
];

impl PathRequest {
    /// A fresh request (CPathfindInformation's constructor) for `walker` (its id, ignored
    /// creatures, radius, personal space, height and object) from `start` to `goal` in the
    /// area `area_id`, stopping `stop_short` before the goal, with its step tolerance
    /// (ComputeStepTolerance). What the move actions set beyond these (their flags) comes
    /// with the action queue.
    pub fn new(walker: &Walker, start: Vec3, goal: Vec3, area_id: u32, stop_short: f32) -> PathRequest {
        let mut info = PathInfo::zeroed();
        for &(offset, value) in CONSTRUCTED {
            info.set(offset, value);
        }
        info.set_f(field::RADIUS, walker.radius);
        info.set_f(field::PERSONAL_SPACE, walker.personal_space);
        info.set_f(field::HEIGHT, walker.height);
        info.set(field::CREATURE, walker.id);
        info.set(field::IGNORE, walker.ignore[0]);
        info.set(field::IGNORE + 4, walker.ignore[1]);
        info.set(field::OBJECT, walker.object);
        info.set(field::SKIP_CREATURES, u32::from(walker.skip_creatures));
        info.set_v(field::GOAL, goal);
        info.set_f(field::STOP_SHORT, stop_short);
        info.set(field::GOAL_AREA, area_id);
        info.set_v(field::START, start);
        info.set(field::START_AREA, area_id);
        // starting a new request: no steps yet, not done.
        info.set(field::STEPS, 0);
        info.set(field::DONE, 0);
        let mut request = PathRequest { info };
        request.compute_step_tolerance();
        request
    }

    /// CPathfindInformation::ComputeStepTolerance: = _ftol(stop short /
    /// radius), or of the stop-short distance itself for a radius of 0.
    pub fn compute_step_tolerance(&mut self) {
        let (stop, radius) = (self.info.f(field::STOP_SHORT), self.info.f(field::RADIUS));
        let tolerance = if radius == 0.0 { ftol(stop as f64) } else { ftol(stop as f64 / radius as f64) };
        self.info.set(field::STEP_TOLERANCE, tolerance as u32);
    }

    pub fn waypoints(&self) -> Vec<[f32; 2]> {
        let count = self.info.i(field::SMOOTH_COUNT).max(0) as usize;
        let Some(block) = self.info.loaded(field::SMOOTH) else { return Vec::new() };
        (0..count / 2).filter_map(|i| Some([block.f(2 * i).ok()?, block.f(2 * i + 1).ok()?])).collect()
    }

    /// The request is finished: a path, or none.
    pub fn done(&self) -> bool {
        self.info.u(field::DONE) != 0
    }
}

/// What one step did: its answer, and what the caller must do to the area (the start moved
/// to a safe spot: SetPosition; a notice of a placeable in a path-point link's way).
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub outcome: Outcome,
    pub effects: Vec<Effect>,
    /// Timer readings the step made.
    pub readings: u32,
    /// How many path points' links the step's graph search worked out, and how many times it asked for
    /// one it had worked out already (walkmesh's `Planner::links_computed`): what the step cost, which
    /// the readings (a count of the planner's checkpoints) do not say.
    pub links_computed: u32,
    pub links_replayed: u32,
}

/// An area's pathfinding: its path points, the scratch CSWSArea keeps between steps (the
/// searches' tables, abort flags and node counts), and the clock.
#[derive(Clone, Debug, Default)]
pub struct Paths {
    pub points: PathPoints,
    pub scratch: AreaScratch,
    pub clock: Clock,
    /// The creatures', where
    /// known; others count as nonzero.
    pub creature_78: BTreeMap<u32, u32>,
    /// Work every link test of the graph search out again at every ask, as the engine does (walkmesh's
    /// `Planner::no_link_cache`: what the tests compare the cached planner with).
    pub no_link_cache: bool,
}

/// The planner's view of a tsl-sim area.
struct SimWorld<'a, W: Walkmesh> {
    area: &'a Area<W>,
    paths: &'a mut Paths,
}

impl<W: Walkmesh> PathWorld for SimWorld<'_, W> {
    type Rooms = W;
    type Objects = Area<W>;

    fn rooms(&self) -> &W {
        &self.area.walkmesh
    }

    fn objects(&self) -> &Area<W> {
        self.area
    }

    fn surface_walk(&self, material: u32) -> Option<i32> {
        self.area.walkmesh.walk(material)
    }

    fn path_points(&self) -> &[PathPoint] {
        &self.paths.points.points
    }

    fn connections(&self) -> &[u32] {
        &self.paths.points.connections
    }

    fn timer(&mut self) -> u64 {
        self.paths.clock.read()
    }

    /// look: every object of the area is a CSWSObject; a placeable drops the
    /// link, a door does when it is static.
    fn blocker(&mut self, id: u32) -> Blocker {
        match self.area.get(ObjectId(id)) {
            None => Blocker::None,
            Some(Thing::Placeable(_)) => Blocker::Placeable,
            Some(Thing::Door(d)) => Blocker::Door(d.is_static != 0),
            Some(_) => Blocker::Other,
        }
    }

    fn creature_radius(&self, id: u32) -> Option<(f32, Vec3)> {
        let c = self.area.creature(ObjectId(id))?;
        Some((c.pathfind.radius, c.data.object.position()))
    }

    fn creature_78(&self, id: u32) -> Option<u32> {
        self.area.creature(ObjectId(id))?;
        Some(self.paths.creature_78.get(&id).copied().unwrap_or(1))
    }

    fn area_id(&self) -> Option<u32> {
        Some(self.area.header.id.0)
    }
}

impl Paths {
    pub fn new(points: PathPoints) -> Paths {
        Paths { points, ..Paths::default() }
    }

    /// One step of the request with `budget` timer units.
    pub fn step<W: Walkmesh>(&mut self, area: &Area<W>, request: &mut PathRequest, budget: u64) -> Checked<Step> {
        let scratch = std::mem::take(&mut self.scratch);
        let info = std::mem::replace(&mut request.info, PathInfo::zeroed());
        let no_link_cache = self.no_link_cache;
        let mut world = SimWorld { area, paths: self };
        let mut planner = Planner::new(&mut world, info, scratch);
        planner.no_link_cache = no_link_cache;
        let outcome = planner.plan(budget);
        let Planner { info, area: scratch, effects, timer_reads, links_computed, links_replayed, .. } = planner;
        request.info = info;
        self.scratch = scratch;
        // The area's walker and search pointers name the request only while it runs.
        self.scratch.walker_set = false;
        self.scratch.searching = false;
        Ok(Step { outcome: outcome?, effects, readings: timer_reads, links_computed, links_replayed })
    }

    /// Where a search for the request can go from its start path point, for the log of a request
    /// that failed: the path points the connections lead to, those the links the engine keeps lead to, the
    /// links it dropped (walkmesh's `Planner::reach`; nothing of the request or the area changes).
    pub fn reach<W: Walkmesh>(&mut self, area: &Area<W>, request: &PathRequest) -> Checked<Reach> {
        let start_point = request.info.u(field::START_POINT);
        let mut world = SimWorld { area, paths: self };
        let mut planner = Planner::new(&mut world, request.info.clone(), AreaScratch::default());
        planner.reach(start_point)
    }

    /// Steps the request until it is done (at most MAX_STEPS + 1 steps, past which the planner
    /// fails it), each with `budget`; the last answer and every step's effects.
    pub fn plan<W: Walkmesh>(&mut self, area: &Area<W>, request: &mut PathRequest, budget: u64) -> Checked<(Outcome, Vec<Effect>)> {
        let mut effects = Vec::new();
        for _ in 0..=MAX_STEPS {
            let step = self.step(area, request, budget)?;
            effects.extend(step.effects);
            if step.outcome != Outcome::InProgress {
                return Ok((step.outcome, effects));
            }
        }
        Ok((Outcome::InProgress, effects))
    }
}

/// The effects a request's steps leave for the area: the creature moved to the safe spot the
/// planner found for its start (CSWSObject::SetPosition with the list kept in order). The
/// placeable notices and the AI master's flag are the game's display and bookkeeping.
pub fn apply<W: Walkmesh>(area: &mut Area<W>, effects: &[Effect]) {
    for effect in effects {
        if let Effect::SetPosition { creature, position } = *effect {
            area.set_position(ObjectId(creature), position.map(f32::to_bits), true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_tolerance_truncates() {
        let walker = Walker::new(5, 0.5, 0.5, 2.0);
        let r = PathRequest::new(&walker, [0.0; 3], [1.0, 0.0, 0.0], 9, 1.9);
        assert_eq!(r.info.i(field::STEP_TOLERANCE), 3);
        let r = PathRequest::new(&Walker { radius: 0.0, ..walker }, [0.0; 3], [1.0, 0.0, 0.0], 9, 2.7);
        assert_eq!(r.info.i(field::STEP_TOLERANCE), 2);
        assert_eq!(r.info.u(field::POINT_STATE), 1);
        assert!(!r.done());
    }

    #[test]
    fn the_clock_ticks_per_reading() {
        let mut c = Clock { time: 10, tick: 7 };
        assert_eq!([c.read(), c.read(), c.read()], [10, 17, 24]);
    }
}
