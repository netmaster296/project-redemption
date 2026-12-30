//! The player walking over the area's walkmesh: camera-relative input, the engine's
//! TestDirectLine for whether a step can be walked, and the walkmesh height under where it
//! ends. No GPU here, so it runs headless in tests and steps the same way from the same inputs.
//!
//! The keys' drive is CSWPlayerControlCamRelative::Control (control.rs) with the game's own step
//! SetPrecalculatedPosition (creature_step.rs over step_scene.rs: `Driven`). G's route (`follow`)
//! is tested as the server's walk along a planned path tests a step. `walk_by`
//! the first cut (the step, else one axis alone), is kept for its tests. The area walked on is a
//! world's own copy or, under `--client messages`, the server's (`World::Server`, `Ground`).
//!
//! Each step also updates the subareas the player is in (`Travel`, tsl-sim's subarea
//! functions as the server runs them for the client's movement), and a transition trigger or
//! door the player walks into leads to its module.

use glam::{Vec2, Vec3};
use tsl_formats::twoda::TwoDA;
use tsl_sim::Thing;
use tsl_sim::subarea::{Crossing, Mover, ScriptEvent, SubareaEvent};
use tsl_sim::transition::{self, Destination, Link, Outcome, Pending, Traveller};
use tsl_walkmesh::{Area, DirectLine, NoObjects};
use tsl_world::ObjectId;

use crate::area::SimArea;

/// pathfinding radius when appearance.2da has no PERSPACE.
const DEFAULT_RADIUS: f32 = 0.6;
/// appearance.2da's HEIGHT for the humanoid rows.
pub const DEFAULT_HEIGHT: f32 = 1.6;
/// creaturespeed.2da row 0 (PC_Movement), which SetMovementRate falls back to.
const DEFAULT_WALK: f32 = 1.7;
const DEFAULT_RUN: f32 = 5.4;
/// A step's part along one axis shorter than this isn't tried as a slide (it is the trig's
/// rounding when the camera looks along the other axis).
const MIN_SLIDE: f32 = 0.001;

/// What the controller asks of the walkmesh.
pub trait Walkmesh {
    /// TestDirectLine with only walls in the way (None: the query declined).
    fn test_direct_line(&self, start: Vec3, end: Vec3, radius: f32, height: f32) -> Option<DirectLine>;
    /// ComputeHeight on the face GetRoom finds: the height under (x, y) and the room it is in
    /// (None over no room, or when the query declined).
    fn compute_height(&self, point: Vec3, hint: Option<i32>) -> Option<(f32, i32)>;
    /// TestDirectLine with its CWalkHitInfo, as SetPrecalculatedPosition asks it (step_scene.rs): the engine's answer
    /// (1 clear, 0 off the walkmesh, -1 a wall, -2 a door or placeable, -3 a creature), the report filled where the
    /// engine's tests fill it; None when the query declined.
    fn test_direct_line_hit(&self, start: Vec3, end: Vec3, radius: f32, height: f32, _hit: &mut tsl_walkmesh::WalkHitInfo) -> Option<i32> {
        self.test_direct_line(start, end, radius, height).map(DirectLine::engine_code)
    }
    /// GetCreatureByGameObjectID: whether a creature of the area has the id.
    fn has_creature(&self, _id: u32) -> bool {
        false
    }
    /// CSWSArea::TestSafeLocationPoint for the walker (None: not modelled, or the query declined).
    fn safe_point(&self, _point: Vec3) -> Option<bool> {
        None
    }
    /// CSWSArea::ComputeSafeLocation for the walker (None: none found, not modelled, or the query declined).
    fn safe_location(&self, _point: Vec3, _range: f32, _check_line: bool) -> Option<Vec3> {
        None
    }
    /// What the server's walk asks of a step before it bumps a friend or posts a door's blocked event (
    /// queries, tsl-walkmesh's `walk::step_queries`: the doors and placeables, then the creatures, for the walker; no
    /// wall). By default an area with no objects: clear. None when the query declined.
    fn step_queries(&self, _from: Vec3, _to: Vec3) -> Option<tsl_walkmesh::walk::StepQueries> {
        Some(CLEAR_STEP)
    }
}

/// What --play walks in: its own copy of the area (the simulation's area as the scene's load built it a second time),
/// the walkmesh alone, or the server's area itself.
pub enum World {
    Sim(Box<crate::area::SimArea>),
    Walls(Area),
    Server,
}

/// The area a walk is tested on this frame: a world's own, or the server's.
#[derive(Clone, Copy)]
pub enum Ground<'a> {
    Sim(&'a crate::area::SimArea),
    Walls(&'a Area),
    /// `World::Server` with no server area handed in (between modules, or a caller without the server): nothing to
    /// walk on, every query declines.
    None,
}

impl World {
    /// The area this world walks on, `server` the server's current area (`World::Server` walks there; the others have
    /// their own and ignore it).
    pub fn ground<'a>(&'a self, server: Option<&'a crate::area::SimArea>) -> Ground<'a> {
        match self {
            World::Sim(sim) => Ground::Sim(sim.as_ref()),
            World::Walls(area) => Ground::Walls(area),
            World::Server => server.map_or(Ground::None, Ground::Sim),
        }
    }

    /// The world as `walker` walks in it (`World::Server`: on nothing; callers with the server use `ground`).
    pub fn walking<'a>(&'a self, walker: &'a tsl_walkmesh::Walker) -> Walking<'a> {
        self.ground(None).walking(walker)
    }

    /// Whether the walk is on the server's own area.
    pub fn is_server(&self) -> bool {
        matches!(self, World::Server)
    }
}

impl<'a> Ground<'a> {
    /// The area as `walker` walks in it.
    pub fn walking(self, walker: &'a tsl_walkmesh::Walker) -> Walking<'a> {
        Walking { ground: self, walker }
    }

    /// The simulation's area walked on, if it is one.
    pub fn sim(self) -> Option<&'a crate::area::SimArea> {
        match self {
            Ground::Sim(sim) => Some(sim),
            _ => None,
        }
    }
}

/// The world as one walker walks in it: in the simulation, TestDirectLine meets the area's
/// doors and placeables (NoNonWalkPolysDetailed) and creatures (NoCreaturesOnLine) as that
/// walker.
pub struct Walking<'a> {
    ground: Ground<'a>,
    walker: &'a tsl_walkmesh::Walker,
}

impl Walkmesh for Walking<'_> {
    fn test_direct_line(&self, start: Vec3, end: Vec3, radius: f32, height: f32) -> Option<DirectLine> {
        match self.ground {
            Ground::Sim(sim) => {
                let escape = crate::step_scene::OverlapEscapeObjects {
                    inner: sim,
                    walker: self.walker,
                    start: start.to_array(),
                    end: end.to_array(),
                };
                let mut objects = tsl_walkmesh::WalkerObjects { objects: &escape, walker: self.walker };
                tsl_walkmesh::test_direct_line(&sim.walkmesh, start.to_array(), end.to_array(), radius, height, &mut objects).ok()
            }
            Ground::Walls(area) => Walkmesh::test_direct_line(area, start, end, radius, height),
            Ground::None => None,
        }
    }

    fn compute_height(&self, point: Vec3, hint: Option<i32>) -> Option<(f32, i32)> {
        match self.ground {
            Ground::Sim(sim) => Walkmesh::compute_height(&sim.walkmesh, point, hint),
            Ground::Walls(area) => Walkmesh::compute_height(area, point, hint),
            Ground::None => None,
        }
    }

    fn test_direct_line_hit(&self, start: Vec3, end: Vec3, radius: f32, height: f32, hit: &mut tsl_walkmesh::WalkHitInfo) -> Option<i32> {
        match self.ground {
            Ground::Sim(sim) => {
                let mut objects = crate::step_scene::ReportObjects { objects: Some(sim), walker: self.walker, report: hit };
                tsl_walkmesh::test_direct_line(&sim.walkmesh, start.to_array(), end.to_array(), radius, height, &mut objects).ok().map(DirectLine::engine_code)
            }
            Ground::Walls(area) => area.test_direct_line_hit(start, end, radius, height, hit),
            Ground::None => None,
        }
    }

    fn has_creature(&self, id: u32) -> bool {
        match self.ground {
            Ground::Sim(sim) => tsl_walkmesh::AreaObjects::creature(sim, id).is_some(),
            _ => false,
        }
    }

    fn safe_point(&self, point: Vec3) -> Option<bool> {
        match self.ground {
            Ground::Sim(sim) => tsl_walkmesh::test_safe_location_point(&sim.walkmesh, sim, point.to_array(), self.walker).ok(),
            _ => None,
        }
    }

    fn safe_location(&self, point: Vec3, range: f32, check_line: bool) -> Option<Vec3> {
        match self.ground {
            Ground::Sim(sim) => {
                let walk = |material: u32| Some(sim.walkmesh.materials.walk(material));
                let found = tsl_walkmesh::compute_safe_location(&sim.walkmesh, sim, point.to_array(), range, self.walker, check_line, walk);
                found.ok().flatten().map(Vec3::from)
            }
            _ => None,
        }
    }

    fn step_queries(&self, from: Vec3, to: Vec3) -> Option<tsl_walkmesh::walk::StepQueries> {
        match self.ground {
            Ground::Sim(sim) => {
                let escape = crate::step_scene::OverlapEscapeObjects {
                    inner: sim,
                    walker: self.walker,
                    start: from.to_array(),
                    end: to.to_array(),
                };
                tsl_walkmesh::walk::step_queries(&escape, from.to_array(), to.to_array(), self.walker).ok()
            }
            Ground::Walls(_) => Some(CLEAR_STEP),
            Ground::None => None,
        }
    }
}

/// queries of a step in an area with no doors, placeables or creatures: clear.
const CLEAR_STEP: tsl_walkmesh::walk::StepQueries = tsl_walkmesh::walk::StepQueries { objects_clear: true, door: None, clear: true, creature: tsl_walkmesh::walk::INVALID, stop: [0.0; 3] };

impl Walkmesh for Area {
    fn test_direct_line(&self, start: Vec3, end: Vec3, radius: f32, height: f32) -> Option<DirectLine> {
        tsl_walkmesh::test_direct_line(self, start.to_array(), end.to_array(), radius, height, &mut NoObjects).ok()
    }

    fn compute_height(&self, point: Vec3, hint: Option<i32>) -> Option<(f32, i32)> {
        let (z, found) = tsl_walkmesh::compute_height(self, point.to_array(), true, hint).ok()?;
        Some((z, found.room? as i32))
    }

    fn test_direct_line_hit(&self, start: Vec3, end: Vec3, radius: f32, height: f32, hit: &mut tsl_walkmesh::WalkHitInfo) -> Option<i32> {
        let walker = tsl_walkmesh::Walker::new(PLAYER_ID, radius, 0.0, height);
        let mut walls = crate::step_scene::ReportObjects::<crate::area::SimArea> { objects: None, walker: &walker, report: hit };
        tsl_walkmesh::test_direct_line(self, start.to_array(), end.to_array(), radius, height, &mut walls).ok().map(DirectLine::engine_code)
    }
}

/// A walk the server's pathfinder planned (tsl-sim's path requests): the points still ahead, and the request it was
/// planned in (its CPathfindInformation, the smoothed path the server's walk walks and PlotPathAroundCreature splices a
/// dispatched into), with how many of its waypoints are behind.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Route {
    pub points: Vec<Vec2>,
    pub request: Option<tsl_sim::path::PathRequest>,
    /// The smoothed path's waypoints already passed (the first is where the walk began).
    pub passed: usize,
}

impl Route {
    /// The route of a request the pathfinder finished: its waypoints after the first (where the walk begins).
    pub fn of_request(request: tsl_sim::path::PathRequest) -> Route {
        Route { points: request.waypoints().into_iter().skip(1).map(Vec2::from).collect(), request: Some(request), passed: 1 }
    }

    /// The path the server's pathfinder plans for `walker` from `from` to `goal` in the
    /// simulation's area, step by step with the deterministic clock (None: no path).
    pub fn plan(sim: &crate::area::SimArea, paths: &mut tsl_sim::path::Paths, walker: &tsl_walkmesh::Walker, from: Vec3, goal: Vec3) -> Option<Route> {
        use tsl_sim::path::{PathRequest, STEP_BUDGET};
        let mut request = PathRequest::new(walker, from.to_array(), goal.to_array(), sim.header.id.0, 0.0);
        let (outcome, _) = paths.plan(sim, &mut request, STEP_BUDGET).ok()?;
        (outcome == tsl_walkmesh::pathfind::Outcome::Done).then(|| Route::of_request(request))
    }

    /// The next point reached: dropped.
    fn reached(&mut self) {
        self.points.remove(0);
        self.passed += 1;
    }

    /// `blocker` is the creature's id in the SIMULATION's numbering (the server's one area, `runner`'s): `None` when the
    /// creature the step met has no counterpart there (the viewer's walking copy of the area numbers its creatures of its
    /// own, `walk_creatures::sim_creature_met`), which is the game's GetCreatureByGameObjectID answering 0.
    pub fn walk_round(&mut self, runner: &mut tsl_sim::script::Runner, walker: u32, blocker: Option<u32>, observer: &mut dyn tsl_sim::script::Observer) -> Result<usize, String> {
        use tsl_walkmesh::walk::walk_field::{AVOIDED, AVOIDED_AT, BLOCKED, TARGET, WALK_INDEX, WAY_ROUND};
        let Some(mut request) = self.request.take() else { return Err("the route has no path request to walk round in".into()) };
        let blocked = request.info.u(BLOCKED).wrapping_add(1);
        request.info.set(BLOCKED, blocked);
        if blocked as i32 > 5 {
            return Err(format!("creatures blocked it {blocked} times (WalkUpdateLocationDistance gives up after 5: the path dropped)"));
        }
        let target = request.info.u(TARGET);
        if target != tsl_walkmesh::walk::INVALID && blocker == Some(target) {
            return Err(format!("the creature in the way ({target:#x}) is the walk's own target"));
        }
        let Some((blocker, at, facing)) = blocker.and_then(|b| runner.creature_of(b).map(|c| (b, c.data.object.position(), c.data.object.orientation()))) else {
            return Err("no creature of the server's area answers to it".into());
        };
        if blocker == request.info.u(AVOIDED) {
            let was = [AVOIDED_AT, AVOIDED_AT + 4, AVOIDED_AT + 8].map(|o| request.info.f(o));
            let moved = [was[0] - at[0], was[1] - at[1], was[2] - at[2]];
            let dd = moved[0] * moved[0] + moved[1] * moved[1] + moved[2] * moved[2];
            // `fcomp; test ah, 0x41; jne`: a NaN counts as not moved.
            #[allow(clippy::neg_cmp_op_on_partial_ord)]
            if !(f64::from(dd) > 9.999_999_747_378_752e-6) {
                return Err(format!("the creature last walked round ({blocker:#x}) still stands where it stood (walk_round stops)"));
            }
        }
        request.info.set(WALK_INDEX, (2 * self.passed) as u32);
        let way_round = request.info.u(WAY_ROUND);
        let held = runner.server.state_mut(walker).motion.path.replace(request);
        let (code, way_after) = runner.plot_path_around_creature(walker, blocker, way_round != 0, observer);
        let mut request = std::mem::replace(&mut runner.server.state_mut(walker).motion.path, held).ok_or("the walker's path record went")?;
        match code {
            1 => {}
            0 => {
                request.info.set(AVOIDED, tsl_walkmesh::walk::INVALID);
                for o in [AVOIDED_AT, AVOIDED_AT + 4, AVOIDED_AT + 8] {
                    request.info.set(o, 0);
                }
                return Err("PlotPathAroundCreature finds no way round".into());
            }
            -2 => return Err("the path ends inside the hexagon round the creature (PlotPathAroundCreature answered -2: the walk pauses there)".into()),
            other => return Err(format!("PlotPathAroundCreature answered {other}")),
        }
        if request.info.u(WAY_ROUND) != u32::from(way_after) {
            request.info.set(WAY_ROUND, u32::from(way_after));
        }
        // The blocker's own walk goes round the other way when it faces the walker's way, the same way when it faces it.
        let mine = request.info.u(WAY_ROUND);
        let walker_facing = runner.creature_of(walker).map_or([0.0; 3], |c| c.data.object.orientation());
        // `test ah, 5; jp`: at or above 0, or unordered, is the same way.
        #[allow(clippy::neg_cmp_op_on_partial_ord)]
        let same = !(walker_facing[0] * facing[0] + walker_facing[1] * facing[1] + walker_facing[2] * facing[2] < 0.0);
        if let Some(p) = runner.server.state_mut(blocker).motion.path.as_mut() {
            p.info.set(WAY_ROUND, if same { u32::from(mine == 0) } else { mine });
        }
        let index = request.info.u(WALK_INDEX) as usize / 2;
        let waypoints = request.waypoints();
        self.points = waypoints.iter().skip(index).map(|&p| Vec2::from(p)).collect();
        self.passed = index;
        self.request = Some(request);
        Ok(self.points.len())
    }

    /// G in --play: a route to the area's next waypoint object after `after` (in the area's
    /// list), its tag and where it stands.
    pub fn to_next_waypoint(ground: Ground<'_>, paths: &mut tsl_sim::path::Paths, walker: &tsl_walkmesh::Walker, from: Vec3, after: &mut usize) -> Option<(Route, String, Vec3)> {
        let sim = ground.sim()?;
        let waypoints: Vec<&tsl_world::Waypoint> = sim
            .things()
            .filter_map(|t| match t {
                tsl_sim::Thing::Waypoint(w) => Some(w.as_ref()),
                _ => None,
            })
            .collect();
        for _ in 0..waypoints.len() {
            *after = after.wrapping_add(1) % waypoints.len();
            let w = waypoints[*after];
            let goal = Vec3::from(w.object.position());
            if let Some(route) = Route::plan(sim, paths, walker, from, goal) {
                return Some((route, String::from_utf8_lossy(&w.object.tag).into_owned(), goal));
            }
        }
        None
    }
}

/// One frame's input: forward and strafe (right) from -1 to 1, relative to the camera.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveInput {
    pub forward: f32,
    pub strafe: f32,
    pub run: bool,
}

/// What a step did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    /// No input: the player stands.
    Idle,
    /// The whole step.
    Walked,
    /// One axis of it, sliding along what blocked the rest.
    Slid,
    /// Nothing of it could be walked.
    Blocked,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlayerController {
    pub pos: Vec3,
    /// Radians counterclockwise from +X: the way the player faces.
    pub facing: f32,
    /// The room the last height came from, which GetRoom tries first next time.
    pub room_hint: Option<i32>,
    pub radius: f32,
    /// appearance.2da HEIGHT: the headroom TestDirectLine checks walls through.
    pub height: f32,
    /// Metres a second: creaturespeed.2da WALKRATE and RUNRATE for appearance.2da MOVERATE
    pub walk_speed: f32,
    pub run_speed: f32,
    /// What TestDirectLine said of the last step `try_move` refused (None: the last step walked, or was refused
    /// for want of a height), so a caller can tell a closed door from a wall or a creature.
    pub refused: Option<DirectLine>,
    /// The creatures the game's step bumped (SetPrecalculatedPosition, calls CSWSCreature::BumpFriends(friend
    /// position, target) only when TestDirectLine answers -3 and the hit report names a creature of the server's area
    /// then tests the line again): step_scene.rs's `bump_friends` records each call here, and the viewer hands them to the
    /// simulation. Taken by the viewer's frame.
    pub bumps: Vec<Bump>,
    /// The creature in the way of the route's last refused step, for the server walk's
    /// way round it (`Route::walk_round`); None when the last step walked or met no creature.
    pub met: Option<u32>,
}

/// A creature a step called CSWSCreature::BumpFriends(friend, a, b) on: the walking world's id for it and the call's two
/// vectors in the game's order (`from`, `to`): SetPrecalculatedPosition passes the position the
/// step began at and the target it was trying; (the server walk's step test, which G's route follows) the
/// step's end and its start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bump {
    pub friend: u32,
    pub from: Vec3,
    pub to: Vec3,
}

impl Bump {
    pub fn line_clear(&self, walk: &impl Walkmesh) -> bool {
        walk.step_queries(self.to, self.from).is_some_and(|q| q.clear)
    }
}

impl PlayerController {
    pub fn new(pos: Vec3, facing: f32) -> PlayerController {
        PlayerController {
            pos,
            facing,
            room_hint: None,
            radius: DEFAULT_RADIUS,
            height: DEFAULT_HEIGHT,
            walk_speed: DEFAULT_WALK,
            run_speed: DEFAULT_RUN,
            refused: None,
            bumps: Vec::new(),
            met: None,
        }
    }

    /// Radius, height and speeds from the creature's appearance.2da row. SetMovementRate finds
    /// the creaturespeed.2da row whose 2DAName matches MOVERATE (ignoring case), else row 0.
    pub fn with_appearance(mut self, appearance: &TwoDA, speeds: &TwoDA, row: usize) -> PlayerController {
        let number = |table: &TwoDA, row: usize, column: &str| table.get(row, column).and_then(|v| v.trim().parse::<f32>().ok());
        self.radius = number(appearance, row, "perspace").unwrap_or(DEFAULT_RADIUS);
        self.height = number(appearance, row, "height").unwrap_or(DEFAULT_HEIGHT);
        let rate = appearance
            .get(row, "moverate")
            .and_then(|name| (0..speeds.rows()).find(|&r| speeds.get(r, "2daname").is_some_and(|n| n.eq_ignore_ascii_case(name))))
            .unwrap_or(0);
        self.walk_speed = number(speeds, rate, "walkrate").unwrap_or(DEFAULT_WALK);
        self.run_speed = number(speeds, rate, "runrate").unwrap_or(DEFAULT_RUN);
        self
    }

    /// Puts the player on the walkmesh under where it stands (its height and room), if there is
    /// a room there.
    pub fn settle(&mut self, walk: &impl Walkmesh) {
        if let Some((z, room)) = walk.compute_height(self.pos, self.room_hint) {
            self.pos.z = z;
            self.room_hint = Some(room);
        }
    }

    /// One frame of `dt` seconds. `camera_yaw` is the camera's yaw (degrees counterclockwise
    /// from +X, as Camera holds it): forward walks the way the camera looks, flattened.
    pub fn step(&mut self, walk: &impl Walkmesh, input: MoveInput, camera_yaw: f32, dt: f32) -> Moved {
        let (sin, cos) = camera_yaw.to_radians().sin_cos();
        let (forward, right) = (Vec2::new(cos, sin), Vec2::new(sin, -cos));
        let mut wish = forward * input.forward + right * input.strafe;
        if wish.length_squared() < 1e-6 || dt <= 0.0 {
            return Moved::Idle;
        }
        if wish.length_squared() > 1.0 {
            wish = wish.normalize();
        }
        self.facing = wish.y.atan2(wish.x);
        let speed = if input.run { self.run_speed } else { self.walk_speed };
        self.walk_by(walk, wish * speed * dt)
    }

    /// Walks `delta` (x, y), else the longer of its axes alone, then the shorter (sliding
    /// along what blocks it). The facing is the caller's.
    pub fn walk_by(&mut self, walk: &impl Walkmesh, delta: Vec2) -> Moved {
        if delta.length_squared() < 1e-12 {
            return Moved::Idle;
        }
        if self.try_move(walk, delta) {
            return Moved::Walked;
        }
        let (x, y) = (Vec2::new(delta.x, 0.0), Vec2::new(0.0, delta.y));
        let axes = if delta.x.abs() >= delta.y.abs() { [x, y] } else { [y, x] };
        for axis in axes {
            if axis.length() >= MIN_SLIDE && self.try_move(walk, axis) {
                return Moved::Slid;
            }
        }
        Moved::Blocked
    }

    /// One frame along `route`, at walking (or running) speed towards its next point, which is dropped once reached.
    pub fn follow(&mut self, walk: &impl Walkmesh, route: &mut Route, run: bool, dt: f32) -> Moved {
        self.follow_scaled(walk, route, run, dt, 1.0)
    }

    pub fn follow_scaled(&mut self, walk: &impl Walkmesh, route: &mut Route, run: bool, dt: f32, speed_multiplier: f32) -> Moved {
        let Some(&next) = route.points.first() else { return Moved::Idle };
        let to = next - self.pos.truncate();
        let distance = to.length();
        let mult = if speed_multiplier.is_finite() && speed_multiplier > 0.0 { speed_multiplier.clamp(0.1, 4.0) } else { 1.0 };
        let travel = if run { self.run_speed } else { self.walk_speed } * mult * dt;
        if distance > 1e-4 {
            self.facing = to.y.atan2(to.x);
        }
        let reached = distance <= travel;
        let delta = if reached { to } else { to / distance * travel };
        if !self.route_step(walk, delta) {
            return Moved::Blocked;
        }
        if reached {
            route.reached();
        }
        Moved::Walked
    }

    /// The route's step by `delta` (x, y), tested as the server's walk tests one (`follow`); false when refused.
    fn route_step(&mut self, walk: &impl Walkmesh, delta: Vec2) -> bool {
        let target = Vec3::new(self.pos.x + delta.x, self.pos.y + delta.y, self.pos.z);
        let Some((z, room)) = walk.compute_height(target, self.room_hint) else {
            self.refused = None;
            return false;
        };
        let end = Vec3::new(target.x, target.y, z);
        let Some(q) = walk.step_queries(self.pos, end) else {
            self.refused = None;
            return false;
        };
        self.met = None;
        if !q.clear {
            if q.creature != tsl_walkmesh::walk::INVALID {
                self.refused = Some(DirectLine::Creature);
                self.met = Some(q.creature);
                // : BumpFriends(creature, &to, &from) on a creature GetCreatureByGameObjectID finds.
                if walk.has_creature(q.creature) {
                    self.bumps.push(Bump { friend: q.creature, from: end, to: self.pos });
                }
            } else {
                self.refused = Some(DirectLine::Object);
            }
            return false;
        }
        self.refused = None;
        self.pos = end;
        self.room_hint = Some(room);
        true
    }

    /// Walks `delta` (x, y) if TestDirectLine clears it, onto the walkmesh height there.
    fn try_move(&mut self, walk: &impl Walkmesh, delta: Vec2) -> bool {
        let target = Vec3::new(self.pos.x + delta.x, self.pos.y + delta.y, self.pos.z);
        let verdict = walk.test_direct_line(self.pos, target, self.radius, self.height);
        self.refused = verdict.filter(|&v| v != DirectLine::Clear);
        if verdict != Some(DirectLine::Clear) {
            return false;
        }
        let Some((z, room)) = walk.compute_height(target, self.room_hint) else { return false };
        self.pos = Vec3::new(target.x, target.y, z);
        self.room_hint = Some(room);
        true
    }
}

// --- subareas and transitions ---------------------------------------------------------------------

/// The player's subareas and the area's transition state, for --play:
/// each step updates the subareas the player is in as the client's movement makes the server
/// do it (CServerExoApp::UpdateSubareasOnMoveTo: crossing, then
/// CSWSCreature::UpdateSubareasOnMoveTo with transitions off), and the events reach the
/// triggers' and doors' transition handling; a transition that goes loads the destination.
#[derive(Clone, Debug, Default)]
pub struct Travel {
    /// The player's subareas.
    pub subareas: Vec<ObjectId>,
    /// The area's transition state.
    pub pending: Pending,
    /// The transition event posted to come again: when (scene time), to which trigger or door,
    /// with which pending id.
    pub again: Option<(f32, ObjectId, u8)>,
    /// ranges.2da's TrapRadius (the trap triggers' circle).
    pub trap_radius: f32,
    /// A note was already printed for a query that declined.
    declined: bool,
}

/// How long the transition's fade lasts before its second event (the handlers post it 500 ms
/// on).
pub const TRANSITION_DELAY: f32 = 0.5;

/// The player in the subarea events: the walk tests' id (none of the area's objects), the
/// party's leader.
fn mover(subareas: &[ObjectId]) -> Mover<'_> {
    Mover { id: ObjectId(PLAYER_ID), subareas, party: true, leader: true }
}

/// The player as the transition handlers ask about it: the player's character, alive.
fn traveller() -> Traveller {
    Traveller { id: ObjectId(PLAYER_ID), player: true, leader: true, dead: false, party: true, hit_points: 1 }
}

/// The player's id in the walk tests and the subarea events.
pub const PLAYER_ID: u32 = tsl_walkmesh::NO_OBJECT;

impl Travel {
    pub fn new(trap_radius: f32) -> Travel {
        Travel { trap_radius, ..Travel::default() }
    }

    /// After the player walked from `from` to `to` at scene time `now`: the subarea events and
    /// what they do; the destination when a transition goes.
    pub fn after_step(&mut self, sim: &mut SimArea, from: Vec3, to: Vec3, now: f32) -> Option<Destination> {
        if from != to {
            let moved = sim.update_subareas_on_move_to(&mover(&self.subareas), from.to_array(), to.to_array(), Crossing::Walked, false, self.trap_radius);
            match moved {
                Ok(moved) => {
                    if let Some(subareas) = moved.subareas {
                        self.subareas = subareas;
                    }
                    for event in moved.events {
                        if let Some(destination) = self.handle(sim, event, now) {
                            return Some(destination);
                        }
                    }
                }
                Err(_) if !self.declined => {
                    self.declined = true;
                    println!("subareas: a subarea test declined (an area of effect the game can't place, or a trigger's index past its points)");
                }
                Err(_) => {}
            }
        }
        match self.again {
            Some((at, object, id)) if now >= at => {
                self.again = None;
                self.transition(sim, object, id, now)
            }
            _ => None,
        }
    }

    /// The subareas the player is in where it arrives (as MovePlayerToArea makes
    /// it: no crossing, transitions off; `events` as its caller's flag, clear), and
    /// what the events do.
    pub fn arrive(&mut self, sim: &mut SimArea, at: Vec3, events: bool, now: f32) -> Option<Destination> {
        let moved = sim.update_subareas_on_jump(&mover(&self.subareas), at.to_array(), events, self.trap_radius).ok()?;
        if let Some(subareas) = moved.subareas {
            self.subareas = subareas;
        }
        moved.events.into_iter().find_map(|event| self.handle(sim, event, now))
    }

    /// One event reaching its subarea's handler.
    fn handle(&mut self, sim: &SimArea, event: SubareaEvent, now: f32) -> Option<Destination> {
        let id = event.subarea;
        let what = match sim.get(id) {
            Some(Thing::Trigger(t)) => format!("trigger {:#x} {:?}", id.0, String::from_utf8_lossy(&t.object.tag)),
            Some(Thing::Door(d)) => format!("door {:#x} {:?}", id.0, String::from_utf8_lossy(&d.object.tag)),
            Some(Thing::Encounter(e)) => format!("encounter {:#x} {:?}", id.0, String::from_utf8_lossy(&e.object.tag)),
            Some(Thing::AreaOfEffect(a)) => format!("area of effect {:#x}", a.object.id.0),
            _ => format!("{:#x}", id.0),
        };
        println!("subareas: {:?} {what}", event.event);
        match (sim.get(id), event.event) {
            (Some(Thing::Trigger(_)), ScriptEvent::Entered) | (Some(Thing::Door(_)), ScriptEvent::Clicked) => self.transition(sim, id, 0, now),
            _ => None,
        }
    }

    /// A trigger's 0xc or a door's 0x1e reaching its transition handling with pending id `id`.
    fn transition(&mut self, sim: &SimArea, object: ObjectId, id: u8, now: f32) -> Option<Destination> {
        let outcome = match sim.get(object)? {
            Thing::Trigger(t) => transition::on_event(&Link::trigger(t), Some(&traveller()), false, true, id, &mut self.pending),
            Thing::Door(d) => transition::on_event(&Link::door(d), Some(&traveller()), false, true, id, &mut self.pending),
            _ => return None,
        };
        match outcome {
            Outcome::Starting { id } => {
                println!("transition: starting (the area pending with id {id}; it goes in {TRANSITION_DELAY} s)");
                self.again = Some((now + TRANSITION_DELAY, object, id));
                None
            }
            Outcome::Go(destination) => {
                println!("transition: to {} at {:?}", destination.module, String::from_utf8_lossy(&destination.tag));
                Some(destination)
            }
            Outcome::PartyApart => {
                println!("transition: the party isn't together (k_trg_transfail)");
                None
            }
            Outcome::Other | Outcome::Nothing | Outcome::Stopped => None,
        }
    }
}

/// What --play needs to go on in another module: the scene, the play state there and the
/// window's title and field of view.
pub struct Arrival {
    pub scene: crate::scene::Scene,
    pub play: crate::window::Play,
    pub title: String,
    pub fov: f32,
}

/// A saved game loaded in place of the scene: its arrival and the overlay for its simulation.
pub struct Loaded {
    pub arrival: Arrival,
    pub overlay: Box<dyn crate::overlay::Overlay>,
}

/// Loads a save slot (the folder given) for the load screen (redemption main sets it).
pub type LoadSave = Box<dyn FnMut(&std::path::Path) -> Result<Loaded, String>>;

/// Writes the game into a slot with the screenshot (Screen.tga's bytes) taken for it; the
/// line to print.
pub type SaveSlot = Box<dyn FnMut(&crate::overlay::SaveRequest, &crate::window::Play, Option<&tsl_sim::server::Server>, Vec<u8>) -> Result<String, String>>;

/// Loads the module a transition leads to and puts the party there (redemption main sets it).
pub type LoadModule = Box<dyn FnMut(&Destination, &crate::window::Play) -> Result<Arrival, String>>;

impl crate::window::Play {
    /// After a step from `from` (scene time `now`): the subarea events and transitions; the
    /// destination when one goes.
    pub fn travel(&mut self, from: Vec3, now: f32) -> Option<Destination> {
        let World::Sim(sim) = &mut self.world else { return None };
        self.travel.after_step(sim, from, self.player.pos, now)
    }
}

// --- the keys' drive: CSWPlayerControlCamRelative::Control ----------------------------------------

/// The player's creature as CSWPlayerControlCamRelative::Control (control.rs, the game's own
/// arithmetic) drives it in --play: its facing (the client creature's, kept as the vector
/// Control last set so no angle round trip creeps in), position, animation speed and turn; the
/// module camera's orientation (the stick camera's YawPitchRoll(look yaw, look pitch, 0), as
/// Control_SetCameraOrientation sets it: its Z axis points back at the viewer); the appearance's
/// drive numbers. Nothing restricts it (the server creature's is 0xffff, alive, the follow
/// camera's mode 3).
pub struct Driven<'a, W: Walkmesh> {
    pub player: &'a mut PlayerController,
    pub walk: &'a W,
    /// The creature's, and the angle it was made for (`player.facing` changed elsewhere
    /// it is made again from the angle).
    pub orientation: &'a mut Option<([f32; 3], f32)>,
    pub camera: [f32; 4],
    pub numbers: crate::control::DriveNumbers,
    pub speed: &'a mut f32,
    pub rate: f32,
    pub turn: f32,
    /// What the last SetPrecalculatedPosition's walk did.
    pub moved: Moved,
}

impl<W: Walkmesh> Driven<'_, W> {
    fn facing(&mut self) -> [f32; 3] {
        match *self.orientation {
            Some((v, angle)) if angle == self.player.facing => v,
            _ => {
                let v = [self.player.facing.cos(), self.player.facing.sin(), 0.0];
                *self.orientation = Some((v, self.player.facing));
                v
            }
        }
    }
}

impl<W: Walkmesh> crate::control::ControlHost for Driven<'_, W> {
    fn server_app(&mut self) -> bool {
        true
    }
    fn creature(&mut self, _id: u32) -> bool {
        true
    }
    fn server_creature(&mut self) -> bool {
        true
    }
    fn dead(&mut self) -> bool {
        false
    }
    fn server_11ac(&mut self) -> bool {
        false
    }
    fn current_hit_points(&mut self) -> i16 {
        1
    }
    fn camera_mode(&mut self) -> u8 {
        3
    }
    fn free_look_turn(&mut self) -> f32 {
        0.0
    }
    fn clear_free_look_turn(&mut self) {}
    fn orientation(&mut self) -> [f32; 3] {
        self.facing()
    }
    fn set_orientation(&mut self, v: [f32; 3]) {
        let n = tsl_world::object::normalize(v);
        self.player.facing = n[1].atan2(n[0]);
        *self.orientation = Some((n, self.player.facing));
    }
    fn set_server_orientation(&mut self, _v: [f32; 3]) {}
    fn camera_orientation(&mut self) -> [f32; 4] {
        self.camera
    }
    fn set_turn(&mut self, turn: f32) {
        self.turn = turn;
    }
    fn animation_speed(&mut self) -> f32 {
        *self.speed
    }
    fn server_flags(&mut self) -> u16 {
        0xffff
    }
    fn set_orientation_1cc(&mut self, _v: [f32; 3]) {}
    fn drive_numbers(&mut self) -> crate::control::DriveNumbers {
        self.numbers
    }
    fn position(&mut self) -> [f32; 3] {
        self.player.pos.to_array()
    }
    fn set_precalculated_position(&mut self, target: [f32; 3]) -> bool {
        use crate::step_scene::{StepScene, Stepped};
        let facing = self.facing();
        let stepped = StepScene::new(&mut *self.player, self.walk, PLAYER_ID, facing).step(target);
        self.moved = match stepped {
            Stepped::Walked => Moved::Walked,
            Stepped::Slid => Moved::Slid,
            Stepped::Refused => Moved::Blocked,
        };
        stepped != Stepped::Refused
    }
    fn reset_camera_to_follow(&mut self) {}
    fn combat_target(&mut self) -> Option<crate::control::CombatTarget> {
        None
    }
    fn reputation(&mut self, _id: u32) -> i32 {
        0
    }
    fn drive_animation_blocked(&mut self) -> bool {
        false
    }
    fn server_position(&mut self) -> [f32; 3] {
        self.player.pos.to_array()
    }
    fn server_orientation(&mut self) -> [f32; 3] {
        self.facing()
    }
    fn set_animation_speed(&mut self, speed: f32, rate: f32) {
        *self.speed = speed;
        self.rate = rate;
    }
    fn set_lean(&mut self, _lean: f32) {}
}

/// The drive numbers of the player's appearance (GetMaxSpeed's DriveMaxSpeed and DriveAnimWalk
/// DRIVEACCL), with stealth / Stealth Run (feat 0xc5) state.
pub fn drive_numbers_for(gait: &crate::motion::Gait, stealth: bool, stealth_run: bool) -> crate::control::DriveNumbers {
    let creature = crate::control::DriveCreature { stealth, stealth_run, accel: gait.drive_accel, max_speed: gait.drive_max, walk_speed: gait.drive_walk };
    crate::control::DriveNumbers { override_a7ffe8: false, option_90: false, creature: Some(creature) }
}

/// The drive numbers of the player's appearance (GetMaxSpeed's DriveMaxSpeed and DriveAnimWalk
/// DRIVEACCL; not sneaking).
pub fn drive_numbers(gait: &crate::motion::Gait) -> crate::control::DriveNumbers {
    drive_numbers_for(gait, false, false)
}

/// The keys' axes as ProcessInput hands them to the control (UpDown, LeftRight): `forward` and
/// `right` from −1 to 1. Control turns `(−LeftRight, UpDown)` by the camera's yaw, which faces
/// back at the viewer, so forward is UpDown −1 and right is LeftRight +1. (The sign CExoInput's
/// PollInput gives the forward key, event 7, is not settled: coop_walk.rs reads +1 from the code;
/// with the stick camera's orientation that would walk toward the camera.)
pub fn drive_axes(forward: f32, right: f32) -> (f32, f32) {
    (-forward, right)
}

/// The facing a creature standing still takes toward the object its orientation is locked on (which the
/// client creature's update runs for `GetLockOrientationToObject`): the vector from it to the object with its z
/// dropped, normalised when its square is above 0.00001 (the double
/// 9.999999747378752e-06 the engine compares with); none otherwise. The angle of the facing about z.
pub fn facing_toward_locked(own: Vec3, object: Vec3) -> Option<f32> {
    let d = Vec3::new(object.x - own.x, object.y - own.y, 0.0);
    if (d.dot(d) as f64) <= 9.999_999_747_378_752e-6 {
        return None;
    }
    let n = d.normalize();
    Some(n.y.atan2(n.x))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_walkmesh::test_mesh::two_rooms;

    #[test]
    fn a_locked_creature_faces_the_object_ignoring_its_height() {
        // The object north-east and above: the facing is the plane's.
        let f = facing_toward_locked(Vec3::new(1.0, 1.0, 0.0), Vec3::new(3.0, 3.0, 5.0)).unwrap();
        assert!((f - std::f32::consts::FRAC_PI_4).abs() < 1e-6, "{f}");
        // Behind it (the door south-west at -125 degrees, as the medical bay door stood from the player).
        let f = facing_toward_locked(Vec3::new(-21.77, -6.64, 9.06), Vec3::new(-22.3, -7.9, 9.0)).unwrap();
        assert!(f < -1.9 && f > -2.3, "{f}");
        // On top of it, or nearly (0.003 m): no turn, the creature keeps its facing.
        assert_eq!(facing_toward_locked(Vec3::ZERO, Vec3::new(0.0, 0.0, 3.0)), None);
        assert_eq!(facing_toward_locked(Vec3::ZERO, Vec3::new(0.003, 0.0, 0.0)), None);
        assert!(facing_toward_locked(Vec3::ZERO, Vec3::new(0.004, 0.0, 0.0)).is_some());
    }

    #[test]
    fn stealth_without_stealth_run_caps_drive_speed_to_walk() {
        let gait = crate::motion::Gait { drive_accel: 40.0, drive_max: 5.4, drive_walk: 1.75, ..Default::default() };
        let normal = drive_numbers_for(&gait, false, false);
        let sneaking = drive_numbers_for(&gait, true, false);
        let stealth_run = drive_numbers_for(&gait, true, true);
        assert_eq!(crate::control::get_max_speed(&normal), 5.4);
        assert_eq!(crate::control::get_max_speed(&sneaking), 1.75);
        assert_eq!(crate::control::get_max_speed(&stealth_run), 5.4);
    }

    const WALK: MoveInput = MoveInput { forward: 1.0, strafe: 0.0, run: false };

    /// Room 0 of two_rooms is a flat 4 x 4 floor at z = 0 from (0, 0), with nothing west of
    /// x = 0.
    #[test]
    fn flat_ground_keeps_z_and_its_edge_blocks() {
        let area = two_rooms();
        let mut player = PlayerController::new(Vec3::new(0.5, 1.5, 0.0), 0.0);
        player.settle(&area);
        assert_eq!((player.pos.z, player.room_hint), (0.0, Some(0)));
        // Camera yaw 0 looks along +X.
        for _ in 0..10 {
            assert_eq!(player.step(&area, WALK, 0.0, 0.05), Moved::Walked);
            assert_eq!(player.pos.z, 0.0);
        }
        assert!((player.pos.x - (0.5 + 10.0 * 0.05 * DEFAULT_WALK)).abs() < 1e-5, "{:?}", player.pos);
        assert_eq!(player.facing, 0.0);

        // Walking west (camera turned around) up to the edge: every step stays on the floor,
        // and the one that would leave it is refused.
        let mut blocked = 0;
        for _ in 0..40 {
            let before = player.pos;
            match player.step(&area, WALK, 180.0, 0.05) {
                Moved::Blocked => {
                    blocked += 1;
                    assert_eq!(player.pos, before);
                }
                moved => assert_eq!(moved, Moved::Walked),
            }
            assert!(player.pos.x >= 0.0 && player.pos.z == 0.0, "{:?}", player.pos);
        }
        assert!(blocked > 0, "never reached the edge: {:?}", player.pos);
        // Facing west (+pi or -pi).
        assert!((player.facing.cos() + 1.0).abs() < 1e-6, "{}", player.facing);

        // Diagonally into the edge (north-west, far enough to cross it): the west part is
        // refused, the north part slides.
        let before = player.pos;
        assert_eq!(player.step(&area, WALK, 135.0, 0.2), Moved::Slid);
        assert_eq!(player.pos.x, before.x);
        assert!(player.pos.y > before.y);
    }

    #[test]
    fn a_route_is_followed_point_by_point() {
        let area = two_rooms();
        let mut player = PlayerController::new(Vec3::new(0.5, 0.5, 0.0), 0.0);
        // Clear of the non-walkable square (2, 2)-(3, 3) by more than the radius (0.6).
        let mut route = Route { points: vec![Vec2::new(1.0, 0.5), Vec2::new(1.0, 2.0)], ..Route::default() };
        let mut frames = 0;
        while !route.points.is_empty() && frames < 100 {
            assert_eq!(player.follow(&area, &mut route, false, 0.05), Moved::Walked);
            frames += 1;
        }
        assert!(route.points.is_empty(), "{route:?} after {frames} frames");
        assert_eq!(player.pos, Vec3::new(1.0, 2.0, 0.0));
        assert_eq!(route.passed, 2, "each point reached is counted as passed (the smoothed path's walk index)");
        // North, the way the last leg went.
        assert!((player.facing - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert_eq!(player.follow(&area, &mut route, false, 0.05), Moved::Idle);
        // Off the floor: no room under the step's end (WalkUpdateLocationDistance drops each end onto the walkmesh), so
        // the step is refused for want of a height; the route kept.
        let mut route = Route { points: vec![Vec2::new(-1.0, 2.0)], ..Route::default() };
        let mut moved = Moved::Walked;
        for _ in 0..100 {
            moved = player.follow(&area, &mut route, true, 0.05);
            if moved == Moved::Blocked {
                break;
            }
        }
        assert_eq!((moved, route.points.len(), player.refused), (Moved::Blocked, 1, None));
    }

    /// A walkmesh with a closed door across x = 1.2: NoNonWalkPolysDetailed names door 9 for a step over
    /// the line.
    struct DoorAt1_2<'a>(&'a Area);

    impl Walkmesh for DoorAt1_2<'_> {
        fn test_direct_line(&self, start: Vec3, end: Vec3, radius: f32, height: f32) -> Option<DirectLine> {
            if start.x < 1.2 && end.x >= 1.2 { Some(DirectLine::Object) } else { Walkmesh::test_direct_line(self.0, start, end, radius, height) }
        }

        fn compute_height(&self, point: Vec3, hint: Option<i32>) -> Option<(f32, i32)> {
            Walkmesh::compute_height(self.0, point, hint)
        }

        fn step_queries(&self, from: Vec3, to: Vec3) -> Option<tsl_walkmesh::walk::StepQueries> {
            if from.x < 1.2 && to.x >= 1.2 {
                return Some(tsl_walkmesh::walk::StepQueries { objects_clear: false, door: Some(9), clear: false, creature: tsl_walkmesh::walk::INVALID, stop: [0.6, from.y, 0.0] });
            }
            Some(CLEAR_STEP)
        }
    }

    /// A route that meets a closed door stops there and keeps its points (the caller, `Play::frame`, drops it: the
    /// game's walk opens no door on a route), with no slide along the door: the step is refused whole, the player stays
    /// where the last step put it and `refused` says a door or placeable; a step that walks clears it. The server's walk
    /// tests no wall on a step, so a route along a
    /// wall closer than the radius walks, where a plain TestDirectLine is refused.
    #[test]
    fn a_route_stopped_by_a_door_says_so() {
        let area = two_rooms();
        let door = DoorAt1_2(&area);
        let mut player = PlayerController::new(Vec3::new(0.5, 0.5, 0.0), 0.0);
        let mut route = Route { points: vec![Vec2::new(1.0, 0.5), Vec2::new(1.5, 0.5)], ..Route::default() };
        let mut moved = Moved::Walked;
        let mut before = player.pos;
        for _ in 0..100 {
            before = player.pos;
            moved = player.follow(&door, &mut route, false, 0.05);
            if moved == Moved::Blocked {
                break;
            }
        }
        assert_eq!((moved, route.points.len(), player.refused), (Moved::Blocked, 1, Some(DirectLine::Object)));
        assert_eq!(player.pos, before, "nothing slides: the refused step leaves the player where it stood");
        assert!(player.pos.x < 1.2 && player.bumps.is_empty() && player.met.is_none(), "{:?}", player.pos);
        // The same refused step again: still refused, still in place (no creep along the door).
        assert_eq!(player.follow(&door, &mut route, false, 0.05), Moved::Blocked);
        assert_eq!(player.pos, before);
        // A step that walks clears it.
        let mut route = Route { points: vec![Vec2::new(0.9, 0.5)], ..Route::default() };
        assert_eq!(player.follow(&area, &mut route, false, 0.05), Moved::Walked);
        assert_eq!(player.refused, None);
        // Past the non-walkable square (2, 2)-(3, 3), 0.4 m south of it (the radius 0.6): TestDirectLine refuses the
        // plain step there, the route's step is not a wall test and walks.
        let mut player = PlayerController::new(Vec3::new(1.5, 1.6, 0.0), 0.0);
        assert_ne!(Walkmesh::test_direct_line(&area, player.pos, Vec3::new(2.5, 1.6, 0.0), player.radius, player.height), Some(DirectLine::Clear), "the plain test meets the square");
        let mut route = Route { points: vec![Vec2::new(2.5, 1.6)], ..Route::default() };
        for _ in 0..100 {
            if route.points.is_empty() {
                break;
            }
            assert_eq!(player.follow(&area, &mut route, false, 0.05), Moved::Walked, "{:?}", player.pos);
        }
        assert!(route.points.is_empty() && player.pos == Vec3::new(2.5, 1.6, 0.0), "{:?}", player.pos);
    }

    /// One creature 7 standing at (1.5, 0.5): NoCreaturesOnLine names it for a step that ends within 1 m
    /// of it.
    struct CreatureOnRoute {
        area: Area,
    }

    impl Walkmesh for CreatureOnRoute {
        fn test_direct_line(&self, start: Vec3, end: Vec3, radius: f32, height: f32) -> Option<DirectLine> {
            Walkmesh::test_direct_line(&self.area, start, end, radius, height)
        }
        fn compute_height(&self, point: Vec3, hint: Option<i32>) -> Option<(f32, i32)> {
            Walkmesh::compute_height(&self.area, point, hint)
        }
        fn has_creature(&self, id: u32) -> bool {
            id == 7
        }
        fn step_queries(&self, _from: Vec3, to: Vec3) -> Option<tsl_walkmesh::walk::StepQueries> {
            if to.truncate().distance(Vec2::new(1.5, 0.5)) < 1.0 {
                return Some(tsl_walkmesh::walk::StepQueries { objects_clear: true, door: None, clear: false, creature: 7, stop: [0.5, 0.5, 0.0] });
            }
            Some(CLEAR_STEP)
        }
    }

    /// A route that meets a creature stops in front of it, whole (no slide round it: the server's walk moves its creature
    /// along the path only), names the creature for the server walk's way round it (`met`, which Play::frame hands to
    /// `Route::walk_round`), and asks BumpFriends of it with arguments: the step's end, then its start.
    #[test]
    fn a_route_stopped_by_a_creature_names_it_and_asks_a_bump() {
        let world = CreatureOnRoute { area: two_rooms() };
        let mut player = PlayerController::new(Vec3::new(0.2, 0.5, 0.0), 0.0);
        let mut route = Route { points: vec![Vec2::new(3.0, 0.5)], ..Route::default() };
        let mut moved = Moved::Walked;
        let mut before = player.pos;
        for _ in 0..100 {
            before = player.pos;
            moved = player.follow(&world, &mut route, false, 0.05);
            if moved == Moved::Blocked {
                break;
            }
        }
        assert_eq!((moved, player.refused, player.met), (Moved::Blocked, Some(DirectLine::Creature), Some(7)));
        assert_eq!(player.pos, before, "the player stands where the last step left it, in front of the creature");
        assert!(player.pos.x < 0.6, "{:?}", player.pos);
        let step = (route.points[0] - player.pos.truncate()).normalize() * player.walk_speed * 0.05;
        let end = Vec3::new(player.pos.x + step.x, player.pos.y + step.y, 0.0);
        assert_eq!(player.bumps.last(), Some(&Bump { friend: 7, from: end, to: player.pos }), "BumpFriends(creature, &to, &from)");
        // A step that walks forgets the creature.
        let mut back = Route { points: vec![Vec2::new(0.2, 0.5)], ..Route::default() };
        assert_eq!(player.follow(&world, &mut back, false, 0.05), Moved::Walked);
        assert_eq!((player.met, player.refused), (None, None));
    }

    /// A creature that always stands in the line (TestDirectLine -3 with a hit the slides do not take, kind 0) on a spot
    /// that is not safe: SetPrecalculatedPosition bumps, asks the safe location, which it writes into the creature's own
    /// and the step is refused; the creature stays at the safe location, not where it began.
    struct Crowded {
        area: Area,
        safe: Option<Vec3>,
    }

    impl Walkmesh for Crowded {
        fn test_direct_line(&self, start: Vec3, end: Vec3, radius: f32, height: f32) -> Option<DirectLine> {
            Walkmesh::test_direct_line(&self.area, start, end, radius, height)
        }
        fn compute_height(&self, point: Vec3, hint: Option<i32>) -> Option<(f32, i32)> {
            Walkmesh::compute_height(&self.area, point, hint)
        }
        fn test_direct_line_hit(&self, _start: Vec3, _end: Vec3, _radius: f32, _height: f32, hit: &mut tsl_walkmesh::WalkHitInfo) -> Option<i32> {
            hit.kind = 0;
            hit.object = 7;
            Some(-3)
        }
        fn has_creature(&self, id: u32) -> bool {
            id == 7
        }
        fn safe_point(&self, _point: Vec3) -> Option<bool> {
            Some(self.safe.is_none())
        }
        fn safe_location(&self, _point: Vec3, _range: f32, _check_line: bool) -> Option<Vec3> {
            self.safe
        }
    }

    #[test]
    fn a_refused_step_keeps_the_safe_location_it_was_moved_to() {
        let world = Crowded { area: two_rooms(), safe: Some(Vec3::new(0.9, 1.3, 0.0)) };
        let mut player = PlayerController::new(Vec3::new(1.0, 1.5, 0.0), 0.0);
        let stepped = crate::step_scene::StepScene::new(&mut player, &world, PLAYER_ID, [1.0, 0.0, 0.0]).step([1.1, 1.5, 0.0]);
        assert_eq!(stepped, crate::step_scene::Stepped::Refused);
        assert_eq!(player.pos, Vec3::new(0.9, 1.3, 0.0), "ComputeSafeLocation's out-parameter is the creature's");
        assert_eq!(player.bumps.first().map(|b| b.friend), Some(7));
        // Safe where it stands: nothing moves it, the refused step leaves it in place.
        let world = Crowded { area: two_rooms(), safe: None };
        let mut player = PlayerController::new(Vec3::new(1.0, 1.5, 0.0), 0.0);
        let stepped = crate::step_scene::StepScene::new(&mut player, &world, PLAYER_ID, [1.0, 0.0, 0.0]).step([1.1, 1.5, 0.0]);
        assert_eq!((stepped, player.pos), (crate::step_scene::Stepped::Refused, Vec3::new(1.0, 1.5, 0.0)));
    }

    /// `World::Server` has no area of its own: it walks on the server's area handed in, and on nothing without one.
    #[test]
    fn the_server_world_walks_on_the_area_handed_in() {
        assert!(World::Server.is_server() && !World::Walls(two_rooms()).is_server());
        assert!(matches!(World::Server.ground(None), Ground::None));
        let walker = tsl_walkmesh::Walker::new(PLAYER_ID, 0.6, 0.6, 1.6);
        let server = World::Server;
        let none = server.ground(None).walking(&walker);
        assert_eq!(none.compute_height(Vec3::new(1.0, 1.0, 0.0), None), None);
        assert_eq!(none.test_direct_line(Vec3::new(1.0, 1.0, 0.0), Vec3::new(1.1, 1.0, 0.0), 0.6, 1.6), None);
        assert_eq!(none.step_queries(Vec3::new(1.0, 1.0, 0.0), Vec3::new(1.1, 1.0, 0.0)), None);
        // A world with its own area ignores the server's.
        let walls = World::Walls(two_rooms());
        assert!(matches!(walls.ground(None), Ground::Walls(_)));
        assert!(walls.ground(None).walking(&walker).compute_height(Vec3::new(1.0, 1.0, 0.0), None).is_some());
    }

    #[test]
    fn no_input_stands_still() {
        let area = two_rooms();
        let mut player = PlayerController::new(Vec3::new(1.5, 1.5, 0.0), 1.0);
        assert_eq!(player.step(&area, MoveInput::default(), 30.0, 0.05), Moved::Idle);
        assert_eq!((player.pos, player.facing), (Vec3::new(1.5, 1.5, 0.0), 1.0));
    }

    /// the game's Control (control.rs) through `Driven` on the test mesh: forward with the camera
    /// looking along +X runs the player along +X at DRIVEMAXSPEED, onto the walkmesh's height
    /// strafing right turns it toward -Y; the floor's west edge refuses the step (the velocity
    /// keeps building against it, as in the engine, and is cleared).
    #[test]
    fn the_games_control_drives_the_player_over_the_walkmesh() {
        use crate::control::{CamRelative, InitNumbers};
        let area = two_rooms();
        let gait = crate::motion::Gait::default();
        let mut player = PlayerController::new(Vec3::new(0.5, 1.5, 0.0), 0.0);
        player.settle(&area);
        let mut control = CamRelative::for_viewer(&InitNumbers { max_turn: 1500.0, min_turn: 150.0, dps: 200.0, acceleration: 500.0, deceleration: 2000.0 });
        let (mut orientation, mut speed) = (None, 0.0f32);
        let mut frame = |player: &mut PlayerController, control: &mut CamRelative, forward: f32, right: f32, yaw: f32| {
            let (up, side) = drive_axes(forward, right);
            control.set_up_down(up);
            control.set_left_right(side);
            let camera = crate::head_turn::yaw_pitch_roll(yaw, 90.0, 0.0);
            let mut host = Driven { player, walk: &area, orientation: &mut orientation, camera, numbers: drive_numbers(&gait), speed: &mut speed, rate: 0.0, turn: 0.0, moved: Moved::Idle };
            control.control(&mut host, 1.0 / 30.0);
            (*host.speed, host.moved)
        };
        // The camera looks along +X (engine yaw -90).
        let mut last = (0.0, Moved::Idle);
        for _ in 0..15 {
            last = frame(&mut player, &mut control, 1.0, 0.0, -90.0);
        }
        assert!((last.0 - 5.4).abs() < 0.1, "{last:?}");
        // the game's step (creature_step.rs) meets the hole's corner (2, 2) 0.5 from the line, inside the radius 0.6:
        // a corner hit (detail 2) slides the target 0.06 m across the way a try, so the creature passes under it.
        assert!(player.pos.x > 2.0 && player.pos.y < 1.45 && player.pos.y > 1.3 && player.pos.z == 0.0, "{:?}", player.pos);
        // Strafing right (the camera still along +X): the creature turns toward -Y.
        for _ in 0..30 {
            frame(&mut player, &mut control, 0.0, 1.0, -90.0);
        }
        assert!(player.facing < -1.0, "{}", player.facing);
        // Back west into the floor's edge (camera along -X): refused at x = 0, cleared.
        let mut refused = false;
        for _ in 0..90 {
            let (_, moved) = frame(&mut player, &mut control, 1.0, 0.0, 90.0);
            refused |= moved == Moved::Blocked;
            assert!(player.pos.x >= 0.0, "{:?}", player.pos);
        }
        assert!(refused && control.facing == [0.0; 3], "{:?}", control.facing);
    }

    /// A flat floor with one creature standing on it: the line test answers -3 for a walk that comes within `reach` of it,
    /// with the report a creature's circle fills (a side, the normal back along the walk, the creature's id).
    struct OneCreature {
        area: Area,
        at: Vec2,
        reach: f32,
        id: u32,
    }

    impl OneCreature {
        fn near(&self, start: Vec3, end: Vec3) -> bool {
            let (a, b) = (start.truncate(), end.truncate());
            let t = if (b - a).length_squared() > 0.0 { ((self.at - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0) } else { 0.0 };
            (a + (b - a) * t).distance(self.at) < self.reach - 1e-3
        }
    }

    impl Walkmesh for OneCreature {
        fn test_direct_line(&self, start: Vec3, end: Vec3, radius: f32, height: f32) -> Option<DirectLine> {
            if self.near(start, end) { Some(DirectLine::Creature) } else { Walkmesh::test_direct_line(&self.area, start, end, radius, height) }
        }
        fn compute_height(&self, point: Vec3, hint: Option<i32>) -> Option<(f32, i32)> {
            Walkmesh::compute_height(&self.area, point, hint)
        }
        fn test_direct_line_hit(&self, start: Vec3, end: Vec3, radius: f32, height: f32, hit: &mut tsl_walkmesh::WalkHitInfo) -> Option<i32> {
            if !self.near(start, end) {
                return Walkmesh::test_direct_line_hit(&self.area, start, end, radius, height, hit);
            }
            let back = (start - end).truncate().normalize();
            hit.kind = 1;
            hit.stop = [self.at.x + back.x * self.reach, self.at.y + back.y * self.reach, 0.0];
            hit.normal = [back.x, back.y, 0.0];
            hit.object = self.id;
            hit.detail = 1;
            Some(-3)
        }
        fn has_creature(&self, id: u32) -> bool {
            id == self.id
        }
    }

    /// SetPrecalculatedPosition calls BumpFriends(the creature the hit names, the position, the target) on a
    /// creature in its way (TestDirectLine -3), each try; a step that meets a wall (-1) or nothing bumps nobody.
    #[test]
    fn a_step_into_a_creature_asks_for_a_bump() {
        let world = OneCreature { area: two_rooms(), at: Vec2::new(1.5, 1.5), reach: 0.7, id: 7 };
        let mut player = PlayerController::new(Vec3::new(0.5, 1.5, 0.0), 0.0);
        player.settle(&world);
        let facing = [1.0, 0.0, 0.0];
        let target = Vec3::new(1.1, 1.5, 0.0);
        let stepped = crate::step_scene::StepScene::new(&mut player, &world, PLAYER_ID, facing).step(target.to_array());
        // Nobody moved the creature (the simulation answers the bump): the line is -3 again, and the target slid along the hit's
        // stop point is taken: the player ends against the creature's circle, not through it.
        assert_eq!(stepped, crate::step_scene::Stepped::Slid, "the step is cut short at the creature's circle");
        assert!(player.pos.x > 0.5 && player.pos.x < 0.85, "the player stands against the creature, not in it: {:?}", player.pos);
        assert!(!player.bumps.is_empty(), "BumpFriends is called on the creature in the way");
        assert_eq!(player.bumps[0], Bump { friend: 7, from: Vec3::new(0.5, 1.5, 0.0), to: target });
        assert!(player.bumps.iter().all(|b| b.friend == 7 && b.from == Vec3::new(0.5, 1.5, 0.0)), "{:?}", player.bumps);
        // Away from it: the step is clear, nothing is bumped.
        player.bumps.clear();
        let to = Vec3::new(player.pos.x - 0.2, 1.5, 0.0);
        let stepped = crate::step_scene::StepScene::new(&mut player, &world, PLAYER_ID, facing).step(to.to_array());
        assert_eq!(stepped, crate::step_scene::Stepped::Walked);
        assert!(player.bumps.is_empty());
        // Into the floor's edge (a wall, -1, with a creature elsewhere on the floor): no bump either.
        let mut player = PlayerController::new(Vec3::new(0.2, 3.5, 0.0), 0.0);
        player.settle(&world);
        let stepped = crate::step_scene::StepScene::new(&mut player, &world, PLAYER_ID, facing).step([-0.3, 3.5, 0.0]);
        assert_ne!(stepped, crate::step_scene::Stepped::Walked, "the wall stops it");
        assert!(player.bumps.is_empty(), "a wall bumps nobody: {:?}", player.bumps);
    }

    #[test]
    fn speeds_from_appearance() {
        let appearance = TwoDA::parse(b"2DA V2.0\n\n label perspace height moverate\n0 pc 0.35 1.6 NORM\n1 odd **** **** NONE\n").unwrap();
        let speeds = TwoDA::parse(b"2DA V2.0\n\n label 2daname walkrate runrate\n0 PC PLAYER 1.70 5.40\n1 Normal NORM 1.75 4.00\n").unwrap();
        let p = PlayerController::new(Vec3::ZERO, 0.0).with_appearance(&appearance, &speeds, 0);
        assert_eq!((p.radius, p.height, p.walk_speed, p.run_speed), (0.35, 1.6, 1.75, 4.0));
        let p = PlayerController::new(Vec3::ZERO, 0.0).with_appearance(&appearance, &speeds, 1);
        assert_eq!((p.radius, p.height, p.walk_speed, p.run_speed), (DEFAULT_RADIUS, DEFAULT_HEIGHT, 1.7, 5.4));
    }

    fn sim_area_with_npc(npc_pos: [f32; 3], npc_perspace: f32) -> SimArea {
        let mut sim = tsl_sim::Area::new(tsl_world::Area::new(ObjectId(1)), two_rooms());
        let npc_id = ObjectId(42);
        let mut npc = tsl_world::Creature::new(npc_id);
        npc.object.set_position(npc_pos.map(f32::to_bits), false);
        npc.object.current_hp = 20;
        npc.object.max_hp = 20;
        let pathfind = tsl_walkmesh::Walker::new(npc_id.0, npc_perspace, npc_perspace, 1.6);
        sim.objects.insert(npc_id, Thing::Creature(Box::new(tsl_sim::Creature { data: npc, pathfind })));
        sim.add_to_list(npc_id);
        sim
    }

    /// Leaving Czerka (`209tel` -> `202tel`/`203tel`) or getting overlapped by an NPC must NEVER
    /// weld the PC in place: walking away escapes cleanly while non-overlapping NPCs stay solid!
    #[test]
    fn overlapping_npc_allows_clean_walk_away_while_non_overlapping_npc_stays_solid() {
        let walker = tsl_walkmesh::Walker::new(PLAYER_ID, 0.4, 0.4, 1.6);

        // 1. Dead-stacked / heavily overlapping NPC (`dist = 0.05 m < 0.81 m` combined radius):
        //    PC can immediately walk away in any separating direction (StepScene, walk_by, AND Route!).
        let sim = sim_area_with_npc([1.05, 1.50, 0.0], 0.4);
        let world = World::Sim(Box::new(sim));
        let walk = world.walking(&walker);

        for dir in [Vec3::new(-0.12, 0.0, 0.0), Vec3::new(0.0, 0.12, 0.0), Vec3::new(0.0, -0.12, 0.0), Vec3::new(0.12, 0.0, 0.0)] {
            let mut player = PlayerController::new(Vec3::new(1.0, 1.5, 0.0), 0.0);
            player.radius = 0.4;
            let target = player.pos + dir;
            let stepped = crate::step_scene::StepScene::new(&mut player, &walk, PLAYER_ID, dir.normalize().to_array()).step(target.to_array());
            assert_eq!(stepped, crate::step_scene::Stepped::Walked, "PC overlapped at 0.05 m must escape along {dir:?}");
            assert!((player.pos - target).truncate().length() < 1e-4);
            assert!(walk.step_queries(Vec3::new(1.0, 1.5, 0.0), target).unwrap().clear);
        }

        // 2. Partially overlapping NPC (`dist = 0.35 m < 0.81 m`):
        //    Walking away escapes cleanly; walking deeper into the NPC slides smoothly instead of trapping!
        let sim = sim_area_with_npc([1.35, 1.50, 0.0], 0.4);
        let world = World::Sim(Box::new(sim));
        let walk = world.walking(&walker);
        let mut player = PlayerController::new(Vec3::new(1.0, 1.5, 0.0), 0.0);
        player.radius = 0.4;
        let away = Vec3::new(0.88, 1.5, 0.0);
        let stepped_away = crate::step_scene::StepScene::new(&mut player, &walk, PLAYER_ID, [-1.0, 0.0, 0.0]).step(away.to_array());
        assert_eq!(stepped_away, crate::step_scene::Stepped::Walked, "Walking away from 0.35 m overlap must succeed");
        assert!((player.pos.x - 0.88).abs() < 1e-4);

        let mut player_in = PlayerController::new(Vec3::new(1.0, 1.5, 0.0), 0.0);
        player_in.radius = 0.4;
        let diag_in = Vec3::new(1.08, 1.56, 0.0);
        let stepped_in = crate::step_scene::StepScene::new(&mut player_in, &walk, PLAYER_ID, [0.8, 0.6, 0.0]).step(diag_in.to_array());
        assert_ne!(stepped_in, crate::step_scene::Stepped::Refused, "Diagonal push against overlapping NPC should slide cleanly, not deadlock");

        // 3. Non-overlapping NPC (`dist = 1.50 m > 0.81 m`):
        //    MUST remain 100% solid (walking forward into the NPC stops at its personal-space circle!).
        let sim_far = sim_area_with_npc([2.50, 1.50, 0.0], 0.4);
        let world_far = World::Sim(Box::new(sim_far));
        let walk_far = world_far.walking(&walker);
        let mut player_far = PlayerController::new(Vec3::new(1.0, 1.5, 0.0), 0.0);
        player_far.radius = 0.4;
        assert_eq!(
            walk_far.test_direct_line(Vec3::new(1.0, 1.5, 0.0), Vec3::new(2.2, 1.5, 0.0), 0.4, 1.6),
            Some(DirectLine::Creature),
            "Non-overlapping NPC must remain solid (zero walk-through regression!)"
        );
        let stepped_far = crate::step_scene::StepScene::new(&mut player_far, &walk_far, PLAYER_ID, [1.0, 0.0, 0.0]).step([2.2, 1.5, 0.0]);
        assert_ne!(stepped_far, crate::step_scene::Stepped::Walked, "Cannot walk through non-overlapping NPC");
        assert!(player_far.pos.x < 1.72, "Must stop outside non-overlapping NPC circle (got x={})", player_far.pos.x);
    }
}
