//! The move-to-point action, rewritten from the engine: CSWSCreature::AIActionMoveToPoint
//! the handler CSWSObject::RunActions calls for an action of kind 1 at the head of
//! a creature's queue, every AI update until it answers complete or failed.
//!
//! It reads the action node's parameters (the goal, its area, the target, the flags, the stop
//! distance, the client's path id, a timeout, the formation offset and a deadline), then:
//! - gives up for a dead creature or a party member at 0 hit points, and leaves a creature the
//! client steers alone while its movement state says the client is walking it
//! - jumps a forced move whose deadline has passed (ForceMoveToPoint), and turns a timeout into
//! that deadline (the move again at the head of the queue)
//! - looks at the target: a creature (where it stands, or the point offset from the client
//! party's formation; far from where the move was aimed it goes again for a safe point near
//! the creature; in use range it is done), a trap (walked to half a metre outside its nearest
//! edge), a trigger, a placeable or a door (in use range: clicked, or a closed door's blocked
//! event; else the move goes again for its use point)
//! - stops a creature that can't move, puts one already within 0.1 of its goal on it
//! - starts the request again when the goal changed, and either walks a path already found
//! (WalkUpdateLocation, or for a creature the client steers nothing more) or takes a step of
//! the pathfinder: a path found starts the walk (WalkUpdateLocation, or
//! WalkUpdateLocation_QuickWalk for a client-steered creature), none found waits 2 to 4
//! seconds (AddPathfindingWaitActionToFront) after starting the request again from where the
//! creature stands.

use crate::geometry::{dot, length, normalize, r, sub, w};
use crate::mesh::{Bad, Checked};
use crate::pathfind::{field, ftol};
use crate::safe::{Walker, compute_safe_location, test_safe_location_point};
use crate::statics::clear_line_of_sight_whole;
use crate::walk::{INVALID, READY, WalkWorld, walk_field};
use crate::Vec3;

pub const IN_PROGRESS: u32 = 1;
pub const COMPLETE: u32 = 2;
pub const FAILED: u32 = 3;

/// The pathfinder step's answers: 1 still planning, 2 a path, 3 none.
pub const PATH_FOUND: u32 = 2;
pub const PATH_FAILED: u32 = 3;

/// The animations the handler asks the virtual at 0x7c for (CSWSCreature::SetAnimation); what
/// lands in is `set_animation::animation_after`'s (an injured creature's walk is 0x276d, READY
/// in combat is PAUSE,...).
pub mod animation {
    pub use crate::walk::animation::{RUN, WALK};
    /// ANIMATION_READY.
    pub const READY: u32 = crate::walk::READY;
    /// Standing (10001): a creature put on its goal.
    pub const PAUSE: u32 = 0x2711;
}

/// The CPathfindInformation fields the handler writes beyond the planner's and the walk's.
pub mod move_field {
    /// The client's path id (low byte of the node's parameter 7).
    pub const CLIENT_PATH: usize = 0x28;
    /// Set when the goal changed: starts the request again.
    pub const NEW_REQUEST: usize = 0x58;
    /// Where the target stood when the handler last looked (three floats).
    pub const TARGET_AT: usize = 0x248;
    /// A forced move's deadline for the client's walk: set and the world time
    /// . AddMoveToPointActionToFront and the timeout clear it.
    pub const DEADLINE_SET: usize = 0x26c;
    pub const DEADLINE: usize = 0x270;
}
use move_field::*;

/// The action node as the handler reads it (CSWSObjectActionNode): its group, its
/// parameter count and its parameters from, a word each (floats as their bits).
/// The handler reads the first 13 whatever the count says where its tests let it, and writes
/// parameter 4 (the target) when the path leads to another object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveNode {
    pub group: u16,
    pub count: u16,
    pub params: [u32; PARAMS],
}

/// The node's parameters the handler reads.
pub const PARAMS: usize = 13;

/// AddMoveToPointActionToFront's arguments, in order: the move again at
/// the head of the queue in the node's group.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveAction {
    pub group: u16,
    pub goal: Vec3,
    pub area: u32,
    pub target: u32,
    pub run: u32,
    pub range: f32,
    /// The timeout (0 on every re-queue).
    pub timeout: f32,
    pub client_path: u32,
    pub client_id: u32,
    pub formation: u32,
    pub bits_7: u32,
    pub shorten: u32,
    pub bit_9: u32,
    /// The formation offset, through a pointer (AddActionToFront reads x and y).
    pub offset: Vec3,
    /// The deadline (day, time of day).
    pub deadline: (u32, u32),
    pub bit_10: u32,
}

/// The target as the handler looks at it (GetGameObject, its kind at +8 and its AsX cast).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MoveTarget {
    /// No object, another kind, or a creature while the server has no module: passed over.
    Other,
    Creature { position: Vec3, area: Option<u32>, bound: (u32, Vec3) },
    /// A trigger (kind 7): its position, and (a trap).
    Trigger { position: Vec3, trap: bool },
    /// A placeable (kind 9): its position.
    Placeable { position: Vec3 },
    /// A door (kind 10): its position, CSWSDoor::GetIsLinked, and (0: closed).
    Door { position: Vec3, linked: bool, open: u8 },
}

/// What the move handlers ask of the game besides the walk's world.
pub trait MoveWorld: WalkWorld {
    // --- the creature -------------------------------------------------------------------------

    // GetDead (0x94), (a member of the party) and the virtual at 0x9c with 0
    // (GetCurrentHitPoints) are `AnimationWorld`'s: SetAnimation asks them too.
    /// : the client steers the creature (its walks are QuickWalk's).
    fn client_steered(&mut self) -> bool;
    /// the movement state (0 walking, 1 stopped, 2 a move was queued or is planning
    /// 3..6 following the party's leader, 7 waiting; -1 a move began), and a write to it.
    fn movement_state(&mut self) -> u32;
    fn set_movement_state(&mut self, state: u32);
    /// non-null: the creature has a CPathfindInformation.
    fn has_request(&mut self) -> bool;
    /// : 1 while an effect makes the creature walk.
    fn forced_walk(&mut self) -> u32;
    /// bit 1: the creature may move (SetMovementRate's row 1 clears it).
    fn mobile(&mut self) -> bool;
    /// : the last creature it attacked (OBJECT_INVALID: none).
    fn last_attack_target(&mut self) -> u32;
    /// : the creature walks through others (its template's IgnoreCrePath).
    fn ignores_creatures(&mut self) -> bool;
    /// CSWSObject::GetArea: its area's object id, None out of any area.
    fn walker_area(&mut self) -> Option<u32>;
    /// : the area id the creature holds.
    fn area_field(&mut self) -> u32;
    /// : running, written.
    fn set_running(&mut self, running: bool);
    /// written.
    fn set_1138(&mut self, value: u32);
    /// : the object the path leads to, written.
    fn set_walking_to(&mut self, id: u32);
    fn start_walk_clock(&mut self);
    /// (8 for a walk: SetActivity(0x3f00, 0, 0)).
    fn activity(&mut self, kind: u32);
    /// and : the milliseconds since the last AI update and the fraction of full
    /// speed, WalkUpdateLocation's inputs.
    fn walk_inputs(&mut self) -> (u32, f32);

    // --- the target ---------------------------------------------------------------------------

    /// GetGameObject(id) and its kind, as the handler looks at it.
    fn move_target(&mut self, id: u32) -> Checked<MoveTarget>;
    /// on the trigger: the point of its edges nearest `from` (the out-parameter
    /// starts at 0).
    fn trigger_point(&mut self, trigger: u32, from: Vec3) -> Checked<Vec3>;
    /// CSWSCreature::GetUseRange(target, point, range, 0, 0) with the point zeroed first: the
    /// point and range as it leaves them (it always writes the range).
    fn use_point(&mut self, target: u32) -> Checked<(Vec3, f32)>;
    /// CSWSCreature::GetIsInUseRange(target, extra, 0, 0).
    fn in_use_range_by(&mut self, target: u32, extra: f32) -> Checked<bool>;

    // --- the client's party -------------------------------------------------------------------

    /// CClientExoApp::GetSWParty: the formation's origin and its rotation (
    /// a quaternion: w, then x, y, z).
    fn party_formation(&mut self) -> Checked<(Vec3, [f32; 4])>;
    /// : set, a rotation of w = 1 or -1 is taken as none.
    fn rotation_shortcut(&mut self) -> bool;

    // --- the world's clock --------------------------------------------------------------------

    /// GetWorldTimer -> GetWorldTime: (day, time of day).
    fn world_time(&mut self) -> (u32, u32);
    /// CWorldTimer::CompareWorldTimes(a, b): 1, 0, -1 (-2 for a time of day past a day).
    fn compare_world_times(&mut self, a: (u32, u32), b: (u32, u32)) -> i32;
    /// CWorldTimer::AddWorldTimes(a, b): None (-2, the out-parameters left) for a time of day
    /// past a day.
    fn add_world_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)>;

    // --- the request --------------------------------------------------------------------------

    /// CPathfindInformation::ResetGridSearchData, ResetWayPointData,
    /// ResetInterTileSearchData.
    fn reset_grid_search(&mut self);
    fn reset_waypoints(&mut self);
    fn reset_inter_tile_search(&mut self);
    /// : the pathfinder step's budget (microseconds).
    fn path_budget(&mut self) -> u32;
    /// on the module: the request started again if says
    /// then a step of the pathfinder (1 planning, 2 a path, 3 none).
    fn path_step(&mut self, budget: u32) -> Checked<u32>;

    // --- what the handler does ----------------------------------------------------------------

    /// CSWSCreature::ForceMoveToPoint with a CSWSForcedAction holding the area, goal and
    /// target: the jump a passed deadline makes.
    fn force_move_to_point(&mut self, area: u32, goal: Vec3, target: u32);
    /// CSWSCreature::AddMoveToPointActionToFront.
    fn add_move_to_front(&mut self, action: &MoveAction);
    /// CSWSCreature::AddPathfindingWaitActionToFront(group, seconds).
    fn add_pathfinding_wait(&mut self, group: u16, seconds: f32);
    /// CSWSCreature::TerminateClientSidePath(client path id).
    fn terminate_client_path(&mut self, client_id: u32);
    /// rand.
    fn rand(&mut self) -> i32;
    /// : set, a forced move whose path failed doesn't jump to its goal.
    fn no_jump_on_failure(&mut self) -> bool;

    // --- the queries, this crate's own unless the world answers otherwise --------------------

    /// CSWSArea::ClearLineOfSight(from, to, ..., OBJECT_INVALID, OBJECT_INVALID, 0, 0) on the
    /// creature's area.
    fn line_of_sight(&mut self, from: Vec3, to: Vec3) -> Checked<bool> {
        Ok(clear_line_of_sight_whole(self.rooms(), self.objects(), from, to, Vec::new(), None, false)?.clear)
    }

    /// CSWSArea::TestSafeLocationPoint(point, the creature's request).
    fn safe_point(&mut self, point: Vec3) -> Checked<bool> {
        let walker = request_walker(self);
        test_safe_location_point(self.rooms(), self.objects(), point, &walker)
    }

    /// CSWSArea::ComputeSafeLocation(point, reach, the creature's request, check_line, out):
    /// None where it found none (it leaves the point in the out-parameter).
    fn safe_location(&mut self, point: Vec3, reach: f32, check_line: bool) -> Checked<Option<Vec3>> {
        let walker = request_walker(self);
        let world = &*self;
        compute_safe_location(world.rooms(), world.objects(), point, reach, &walker, check_line, |m| world.surface_walk(m))
    }

    // --- the levels below, this crate's own unless the world answers otherwise ---------------

    fn walk_update(&mut self) -> Checked<u32> {
        let (elapsed, speed) = self.walk_inputs();
        crate::walk::walk_update_location(self, elapsed, speed)
    }

    /// CSWSCreature::WalkUpdateLocation_QuickWalk(restart).
    fn quick_walk(&mut self, restart: u32) -> Checked<u32>;
}

/// The walker as the area's queries read the creature's CPathfindInformation.
fn request_walker<W: WalkWorld + ?Sized>(world: &W) -> Walker {
    Walker {
        id: world.info(field::CREATURE),
        ignore: [world.info(field::IGNORE), world.info(field::IGNORE + 4)],
        radius: f32::from_bits(world.info(field::RADIUS)),
        personal_space: f32::from_bits(world.info(field::PERSONAL_SPACE)),
        height: f32::from_bits(world.info(field::HEIGHT)),
        skip_creatures: world.info(field::SKIP_CREATURES) != 0,
        object: world.info(field::OBJECT),
    }
}

fn info_f<W: WalkWorld + ?Sized>(world: &W, offset: usize) -> f32 {
    f32::from_bits(world.info(offset))
}

fn info_v<W: WalkWorld + ?Sized>(world: &W, offset: usize) -> Vec3 {
    [info_f(world, offset), info_f(world, offset + 4), info_f(world, offset + 8)]
}

fn set_info_v<W: WalkWorld + ?Sized>(world: &mut W, offset: usize, v: Vec3) {
    for (k, c) in v.into_iter().enumerate() {
        world.set_info(offset + 4 * k, c.to_bits());
    }
}

/// CPathfindInformation::ComputeStepTolerance: = _ftol(stop short / radius)
/// (the quotient unstored), or of the stop-short distance itself for a radius of 0 (test ah
/// 0x44; jp: NaN divides).
pub fn compute_step_tolerance<W: WalkWorld + ?Sized>(world: &mut W) {
    let (stop, radius) = (info_f(world, field::STOP_SHORT), info_f(world, field::RADIUS));
    world.set_info(field::STEP_TOLERANCE, crate::pathfind::reset::step_tolerance(stop, radius));
}

/// `v` rotated by the quaternion (w, x, y, z) as the handler does it inline: the nine products
/// stored, each row's three terms summed as doubles (`z + (y + x)`) and stored.
pub fn rotate(q: [f32; 4], v: Vec3) -> Vec3 {
    let [qw, qx, qy, qz] = q;
    let p = |a: f32, b: f32| r(w(a) * w(b));
    let (xx, yy, zz) = (p(qx, qx), p(qy, qy), p(qz, qz));
    let (xy, xz, xw) = (p(qx, qy), p(qx, qz), p(qx, qw));
    let (yz, yw, zw) = (p(qy, qz), p(qy, qw), p(qz, qw));
    let [ox, oy, oz] = v.map(w);
    let x = oz * ((w(yw) + w(xz)) * 2.0) + (oy * ((w(xy) - w(zw)) * 2.0) + ox * (1.0 - (w(zz) + w(yy)) * 2.0));
    let y = oz * ((w(yz) - w(xw)) * 2.0) + (oy * (1.0 - (w(zz) + w(xx)) * 2.0) + ox * ((w(zw) + w(xy)) * 2.0));
    let z = oz * (1.0 - (w(yy) + w(xx)) * 2.0) + (oy * ((w(xw) + w(yz)) * 2.0) + ox * ((w(xz) - w(yw)) * 2.0));
    [r(x), r(y), r(z)]
}

/// The node's parameters as the handler holds them.
#[derive(Clone, Copy, Debug)]
struct Move {
    group: u16,
    goal: Vec3,
    area: u32,
    target: u32,
    run: u32,
    client_path: u32,
    timed: u32,
    shorten: u32,
    formation: u32,
    bits_7: u32,
    bit_9: u32,
    bit_10: u32,
    range: f32,
    client_id: u32,
    timeout: f32,
    offset: Vec3,
    deadline: (u32, u32),
}

impl Move {
    /// The move again at the head of the queue, as each re-queue passes it (timeout 0).
    fn again(&self, goal: Vec3, area: u32, target: u32, range: f32, bit_9: u32, bit_10: u32) -> MoveAction {
        MoveAction {
            group: self.group,
            goal,
            area,
            target,
            run: self.run,
            range,
            timeout: 0.0,
            client_path: self.client_path,
            client_id: self.client_id,
            formation: self.formation,
            bits_7: self.bits_7,
            shorten: self.shorten,
            bit_9,
            offset: self.offset,
            deadline: self.deadline,
            bit_10,
        }
    }

    /// Both offset components 0 (`test ah, 0x44` twice: NaN isn't 0).
    fn no_offset(&self) -> bool {
        self.offset[0] == 0.0 && self.offset[1] == 0.0
    }
}

/// CSWSCreature::AIActionMoveToPoint on `node`: IN_PROGRESS, COMPLETE or FAILED.
/// `node.params[4]` is written where the engine writes the node.
pub fn ai_action_move_to_point<W: MoveWorld + ?Sized>(world: &mut W, node: &mut MoveNode) -> Checked<u32> {
    if world.dead() == 1 {
        return Ok(FAILED);
    }
    if world.party_member() && world.current_hit_points() <= 0 {
        return Ok(FAILED);
    }
    let state = world.movement_state();
    if world.client_steered() {
        if matches!(state, 0 | 4 | 5 | 6) {
            return Ok(IN_PROGRESS);
        }
    } else {
        world.set_movement_state(u32::MAX);
    }
    if !world.has_request() {
        return Ok(FAILED);
    }
    let m = read_node(world, node)?;
    // The deadline passed: the jump there.
    if m.deadline.0 != 0 && m.deadline.1 != 0 {
        let now = world.world_time();
        if world.compare_world_times(now, m.deadline) >= 0 {
            world.set_movement_state(1);
            world.force_move_to_point(m.area, m.goal, m.target);
            return Ok(COMPLETE);
        }
    }
    let mut m = m;
    // A timeout: the move again with the deadline it gives (`test ah, 0x41; jne`: above 0).
    if m.timed == 1 && m.timeout > 0.0 {
        let now = world.world_time();
        let ms = ftol(w(m.timeout) * 1000.0) as u32;
        if let Some(deadline) = world.add_world_times(now, (0, ms)) {
            m.deadline = deadline;
        }
        let action = m.again(m.goal, m.area, m.target, m.range, m.bit_9, m.bit_10);
        world.add_move_to_front(&action);
        for o in [DEADLINE_SET, DEADLINE, DEADLINE + 4] {
            world.set_info(o, 0);
        }
        world.set_movement_state(1);
        return Ok(COMPLETE);
    }
    if let Some(answer) = look_at_target(world, &mut m)? {
        return Ok(answer);
    }
    // bit 1 clear: it can't move.
    if !world.mobile() {
        if m.client_path == 1 {
            world.terminate_client_path(m.client_id);
        }
        return Ok(FAILED);
    }
    let Some(here) = world.walker_area() else {
        return Ok(IN_PROGRESS);
    };
    // Already there (`test ah, 0x41; jp`: within 0.1, ordered): on the goal if it is safe.
    let to_goal = sub(m.goal, world.walker_position());
    if here == m.area && w(dot(to_goal, to_goal)) <= 0.009_999_999_776_482_582 {
        if world.safe_point(m.goal)? {
            world.set_position(m.goal);
        }
        world.set_animation(animation::PAUSE);
        return Ok(COMPLETE);
    }
    let walker = world.mover().id;
    world.set_info(field::OWNER, u32::from(m.client_path != 0));
    world.set_info(field::CREATURE, walker);
    world.set_info(walk_field::TARGET, m.target);
    world.set_1138(0);
    let (saved, saved_area) = if world.info(field::REVERSED) == 0 {
        (info_v(world, field::GOAL), world.info(field::GOAL_AREA))
    } else {
        (info_v(world, field::START), world.info(field::START_AREA))
    };
    let moved = sub(m.goal, saved);
    // `test ah, 1; jne`: the same goal when within 0.1 (or unordered).
    if saved_area != m.area || w(dot(moved, moved)) >= 0.009_999_999_776_482_582 {
        set_info_v(world, field::GOAL, m.goal);
        world.set_info(field::GOAL_AREA, m.area);
        world.set_info(field::STOP_SHORT, m.range.to_bits());
        compute_step_tolerance(world);
        let start = world.walker_position();
        set_info_v(world, field::START, start);
        let area_field = world.area_field();
        world.set_info(field::START_AREA, area_field);
        world.set_info(NEW_REQUEST, 1);
        world.set_info(field::DONE, 0);
    }
    // A path already found: walk it.
    if world.info(field::DONE) != 0 {
        world.set_animation(if m.run != 0 { animation::RUN } else { animation::WALK });
        world.start_walk_clock();
        world.activity(8);
        world.set_movement_state(0);
        if world.client_steered() {
            return Ok(IN_PROGRESS);
        }
        return world.walk_update();
    }
    world.set_info(field::SHORTEN, m.shorten);
    world.set_info(walk_field::BLOCKED, 0);
    let d = sub(m.goal, world.walker_position());
    // Near the creature it last attacked (`test ah, 5; jp`: within 5, ordered): the grid only.
    if world.last_attack_target() != INVALID && w(dot(d, d)) < 25.0 {
        world.set_info(field::GRID_ONLY, 1);
    }
    if world.client_steered() {
        world.set_movement_state(2);
    }
    if world.ignores_creatures() {
        world.set_info(field::SKIP_CREATURES, 1);
    }
    let budget = world.path_budget();
    let outcome = world.path_step(budget)?;
    world.set_info(field::SHORTEN, 0);
    if outcome == PATH_FOUND {
        let to = world.info(walk_field::TARGET);
        world.set_walking_to(to);
        world.set_info(walk_field::AVOIDED, INVALID);
        set_info_v(world, walk_field::AVOIDED_AT, [0.0; 3]);
        if to != m.target {
            node.params[4] = to;
        }
        world.set_info(CLIENT_PATH, m.client_id & 0xff);
        world.set_info(walk_field::WALK_INDEX, 0);
        if m.run != 0 {
            world.set_animation(animation::RUN);
            world.set_running(true);
        } else {
            world.set_animation(animation::WALK);
            world.set_running(false);
        }
        world.activity(8);
        if world.client_steered() {
            world.start_walk_clock();
            world.set_movement_state(0);
            return world.quick_walk(1);
        }
        return world.walk_update();
    }
    if outcome != PATH_FAILED {
        return Ok(outcome);
    }
    // No path: stand, start again from here, wait 2 to 4 seconds.
    if world.client_steered() {
        world.set_movement_state(2);
    }
    world.set_info(CLIENT_PATH, m.client_id & 0xff);
    world.set_animation(READY);
    if m.client_path == 1 {
        world.terminate_client_path(m.client_id);
    }
    let here = world.walker_position();
    set_info_v(world, field::GOAL, here);
    let area = world.walker_area().ok_or(Bad)?;
    world.set_info(field::GOAL_AREA, area);
    // `cdq; idiv 100`, `fild`, `fdiv 50.0; fadd 2.0` and the store.
    let roll = world.rand().wrapping_rem(100);
    let seconds = r(f64::from(roll) / 50.0 + 2.0);
    world.add_pathfinding_wait(m.group, seconds);
    if world.no_jump_on_failure() {
        return Ok(outcome);
    }
    if m.deadline.0 != 0 && m.deadline.1 != 0 {
        world.set_position(m.goal);
        return Ok(COMPLETE);
    }
    Ok(outcome)
}

/// The node's parameters, and what the handler does with them before it looks at the clock:
/// from bit 10, running off while an effect forces a walk, the stop distance dropped
/// when the goal is within it but out of sight.
fn read_node<W: MoveWorld + ?Sized>(world: &mut W, node: &MoveNode) -> Checked<Move> {
    let p = &node.params;
    let f = |i: usize| f32::from_bits(p[i]);
    let count = node.count;
    let goal = [f(0), f(1), f(2)];
    let target = if count < 5 { INVALID } else { p[4] };
    let flags = if count < 6 { 0 } else { p[5] };
    let bit_10 = (flags & 0x400) >> 10;
    world.set_info(walk_field::STOP_BY_SIGHT, bit_10);
    let mut run = flags & 1;
    if world.forced_walk() == 1 {
        run = 0;
    }
    let mut range = 0.0;
    if count >= 7 {
        range = f(6);
        let d = sub(goal, world.walker_position());
        if !world.in_area() {
            range = 0.0;
        } else if w(dot(d, d)) < w(range) * w(range) {
            // `fcompp; test ah, 5; jp`: within the stop distance (the square unstored): it
            // stands only in sight of the goal.
            let from = world.walker_position();
            if !world.line_of_sight(from, goal)? {
                range = 0.0;
            }
        }
    }
    let mut offset = [0.0; 3];
    if count >= 10 {
        offset = [f(9), f(10), 0.0];
    }
    let deadline = if count >= 12 { (p[11], p[12]) } else { (0, 0) };
    Ok(Move {
        group: node.group,
        goal,
        area: p[3],
        target,
        run,
        client_path: (flags & 2) >> 1,
        timed: (flags & 4) >> 2,
        shorten: (flags & 8) >> 3,
        formation: (flags & 0x70) >> 4,
        bits_7: (flags & 0x180) >> 7,
        bit_9: (flags & 0x200) >> 9,
        bit_10,
        range,
        client_id: if count < 8 { 0 } else { p[7] },
        timeout: if count < 9 { 0.0 } else { f(8) },
        offset,
        deadline,
    })
}

/// The target's part of the handler (the switch on its kind): Some(answer) where it ends the
/// handler. A creature target followed in formation is dropped from `m.target`.
fn look_at_target<W: MoveWorld + ?Sized>(world: &mut W, m: &mut Move) -> Checked<Option<u32>> {
    let walker = world.mover().id;
    match world.move_target(m.target)? {
        MoveTarget::Other => Ok(None),
        MoveTarget::Creature { position, area, bound } => {
            set_info_v(world, TARGET_AT, position);
            match area {
                None => {
                    // A creature between areas: the move goes again for where it is bound,
                    // unless that is within 2 of the goal (`test ah, 0x41; jne`).
                    let (bound_area, bound_at) = bound;
                    let d = sub(bound_at, m.goal);
                    if m.area != bound_area || w(dot(d, d)) > 4.0 {
                        world.add_move_to_front(&m.again(bound_at, bound_area, m.target, m.range, m.bit_9, 0));
                        return Ok(Some(COMPLETE));
                    }
                    Ok(None)
                }
                Some(target_area) => creature_target(world, m, position, target_area),
            }
        }
        MoveTarget::Trigger { position, trap } => {
            set_info_v(world, TARGET_AT, position);
            if trap {
                // A trap: half a metre out from its edge nearest the creature.
                let from = world.walker_position();
                let edge = world.trigger_point(m.target, from)?;
                let out = normalize(sub(from, edge));
                let half = out.map(|c| r(0.5 * w(c)));
                let goal = [r(w(half[0]) + w(edge[0])), r(w(half[1]) + w(edge[1])), r(w(half[2]) + w(edge[2]))];
                m.goal = goal;
                world.add_move_to_front(&m.again(goal, m.area, INVALID, m.range, m.bit_9, 0));
                return Ok(Some(COMPLETE));
            }
            if world.in_use_range_by(m.target, 0.0)? {
                world.post_clicked(walker, m.target);
                return Ok(Some(COMPLETE));
            }
            Ok(None)
        }
        MoveTarget::Placeable { position } => {
            set_info_v(world, TARGET_AT, position);
            if m.bit_9 == 0 {
                return to_use_point(world, m);
            }
            Ok(None)
        }
        MoveTarget::Door { position, linked, open } => {
            set_info_v(world, TARGET_AT, position);
            if linked && world.in_use_range_by(m.target, 0.0)? {
                if open == 0 {
                    world.post_blocked(m.target, walker);
                    return Ok(Some(IN_PROGRESS));
                }
                world.post_clicked(walker, m.target);
                world.set_animation(READY);
                world.reset_grid_search();
                world.reset_waypoints();
                world.reset_inter_tile_search();
                world.set_movement_state(1);
                return Ok(Some(COMPLETE));
            }
            if m.bit_9 == 0 {
                return to_use_point(world, m);
            }
            Ok(None)
        }
    }
}

/// A placeable or door not yet in use range: the move goes again for its use point with its
/// use range (bit 9 set, so this happens once), unless the move is already that (`fucompp;
/// test ah, 0x44; jp`: the same range, and `test ah, 0x41; jne`: the point within a millimetre).
fn to_use_point<W: MoveWorld + ?Sized>(world: &mut W, m: &mut Move) -> Checked<Option<u32>> {
    let (point, range) = world.use_point(m.target)?;
    if range == m.range && !(w(length(sub(point, m.goal))) > 0.001_000_000_047_497_451_3) {
        return Ok(None);
    }
    m.range = range;
    world.add_move_to_front(&m.again(point, m.area, m.target, range, 1, 0));
    world.set_movement_state(1);
    Ok(Some(COMPLETE))
}

/// A creature target in an area: where to stand (the creature, or the formation's point when
/// the move has an offset), the move again for a safe point near it when the goal is too far
/// from it, and done in use range (or on the formation's point).
fn creature_target<W: MoveWorld + ?Sized>(world: &mut W, m: &mut Move, position: Vec3, target_area: u32) -> Checked<Option<u32>> {
    let mut point = position;
    if !m.no_offset() {
        let (origin, q) = world.party_formation()?;
        // `test ah, 0x44; jnp` against 1 and -1.
        let v = if world.rotation_shortcut() && (q[0] == 1.0 || q[0] == -1.0) { m.offset } else { rotate(q, m.offset) };
        point = [r(w(v[0]) + w(origin[0])), r(w(v[1]) + w(origin[1])), r(w(v[2]) + w(origin[2]))];
        m.target = INVALID;
    }
    let from = world.walker_position();
    // A fifth of the way from the creature (`test ah, 0x41; jne`: at least 2, NaN 2).
    let slack = r(w(length(sub(from, point))) / 2.5);
    let slack = if !(slack > 2.0) { 2.0 } else { slack };
    let off = sub(m.goal, point);
    let off_by = dot(off, off);
    // `fcompp; test ah, 5; jp`: the squared slack (stored) below the goal's distance (ordered).
    if target_area != m.area || r(w(slack) * w(slack)) < off_by {
        if let Some(safe) = world.safe_location(point, 20.0, true)? {
            point = safe;
        }
        let near = sub(position, point);
        if dot(near, near) < off_by {
            world.add_move_to_front(&m.again(point, target_area, m.target, m.range, m.bit_9, 0));
            return Ok(Some(COMPLETE));
        }
    }
    let (_, use_range) = world.use_point(m.target)?;
    if m.no_offset() {
        if world.in_use_range_by(m.target, r(w(m.range) - w(use_range)))? {
            world.reset_at_end_of_path();
            world.set_animation(READY);
            world.set_movement_state(1);
            return Ok(Some(COMPLETE));
        }
    } else {
        let d = sub(world.walker_position(), point);
        // `test ah, 5; jp`: on the formation's point (ordered).
        if w(dot(d, d)) < 0.001_000_000_047_497_451_3 {
            world.reset_at_end_of_path();
            world.set_movement_state(1);
            world.set_animation(READY);
            return Ok(Some(COMPLETE));
        }
    }
    Ok(None)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::area::Rooms;
    use crate::collision::WalkHitInfo;
    use crate::pathfind::{Blocker, PathPoint, PathWorld};
    use crate::room::RoomMesh;
    use crate::safe::{AreaObjects, Creature};
    use crate::statics::{StaticBox, Statics};
    use crate::set_animation::{AnimationWorld, animation_after};
    use crate::walk::{Mover, Step, Target};

    /// An area with no rooms and no objects: the mock answers the queries itself.
    pub(crate) struct Empty;

    impl Rooms for Empty {
        fn count(&self) -> usize {
            0
        }

        fn mesh(&self, _: usize) -> Option<RoomMesh<'_>> {
            None
        }

        fn is_placeholder(&self, _: usize) -> bool {
            false
        }
    }

    impl AreaObjects for Empty {
        fn count(&self) -> usize {
            0
        }

        fn id(&self, _: usize) -> u32 {
            INVALID
        }

        fn x(&self, _: u32) -> Option<f32> {
            None
        }

        fn creature(&self, _: u32) -> Option<Creature> {
            None
        }

        fn no_doors_or_placeables(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32, _: u32) -> Checked<bool> {
            Ok(true)
        }

        fn no_doors_or_placeables_near(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32) -> Checked<bool> {
            Ok(true)
        }
    }

    impl Statics for Empty {
        fn box_count(&self) -> usize {
            0
        }

        fn static_box(&self, _: usize) -> StaticBox {
            StaticBox { min: [0.0; 3], max: [0.0; 3], id: INVALID }
        }

        fn door(&self, _: u32) -> Option<Option<u8>> {
            None
        }

        fn walkmesh_clear(&self, _: u32, _: Vec3, _: Vec3, _: f32, _: f32, _: f32, _: Option<&mut WalkHitInfo>) -> Checked<bool> {
            Ok(true)
        }
    }

    /// A creature and its request as the handler sees them, answering every call as set up
    /// and noting what the handler does.
    pub(crate) struct Mock {
        pub info: Vec<u32>,
        pub position: Vec3,
        pub state: u32,
        pub steered: bool,
        pub animation: u32,
        pub running: Option<bool>,
        pub area: Option<u32>,
        pub target: MoveTarget,
        pub use_point: (Vec3, f32),
        pub in_use_range: bool,
        pub formation: (Vec3, [f32; 4]),
        pub now: (u32, u32),
        pub path: u32,
        pub walk: u32,
        pub roll: i32,
        pub safe: bool,
        pub calls: Vec<String>,
        /// SetAnimation's view of the creature.
        pub party: bool,
        pub hit_points: i16,
        pub max_hit_points: i16,
        pub in_combat: bool,
        pub client_shows_gait: bool,
    }

    impl Mock {
        pub(crate) fn new() -> Mock {
            let mut info = vec![0; 0x278 / 4];
            info[field::RADIUS / 4] = 0.5f32.to_bits();
            info[field::GOAL_AREA / 4] = INVALID;
            Mock {
                info,
                position: [10.0, 10.0, 0.0],
                state: 1,
                steered: false,
                animation: READY,
                running: None,
                area: Some(0x100),
                target: MoveTarget::Other,
                use_point: ([0.0; 3], 1.0),
                in_use_range: false,
                formation: ([0.0; 3], [1.0, 0.0, 0.0, 0.0]),
                now: (5, 1000),
                path: PATH_FOUND,
                walk: IN_PROGRESS,
                roll: 12345,
                safe: true,
                calls: Vec::new(),
                party: false,
                hit_points: 10,
                max_hit_points: 10,
                in_combat: false,
                client_shows_gait: true,
            }
        }

        pub(crate) fn f(&self, offset: usize) -> f32 {
            f32::from_bits(self.info[offset / 4])
        }
    }

    impl PathWorld for Mock {
        type Rooms = Empty;
        type Objects = Empty;

        fn rooms(&self) -> &Empty {
            &Empty
        }

        fn objects(&self) -> &Empty {
            &Empty
        }

        fn surface_walk(&self, _: u32) -> Option<i32> {
            Some(1)
        }

        fn path_points(&self) -> &[PathPoint] {
            &[]
        }

        fn connections(&self) -> &[u32] {
            &[]
        }

        fn timer(&mut self) -> u64 {
            0
        }

        fn blocker(&mut self, _: u32) -> Blocker {
            Blocker::None
        }

        fn creature_radius(&self, _: u32) -> Option<(f32, Vec3)> {
            None
        }

        fn creature_78(&self, _: u32) -> Option<u32> {
            None
        }

        fn area_id(&self) -> Option<u32> {
            self.area
        }
    }

    impl WalkWorld for Mock {
        fn in_area(&mut self) -> bool {
            self.area.is_some()
        }

        fn walker_position(&mut self) -> Vec3 {
            self.position
        }

        fn mover(&mut self) -> Mover {
            Mover { id: 0x42, position: self.position, facing: [1.0, 0.0, 0.0], animation: self.animation }
        }

        fn info(&self, offset: usize) -> u32 {
            self.info[offset / 4]
        }

        fn set_info(&mut self, offset: usize, value: u32) {
            self.info[offset / 4] = value;
        }

        fn smooth(&mut self, _: usize) -> Checked<f32> {
            Err(Bad)
        }

        fn free_smooth(&mut self) {}

        fn use_range(&mut self, _: u32) -> Checked<Option<(Vec3, f32)>> {
            Ok(None)
        }

        fn object_exists(&self, _: u32) -> bool {
            false
        }

        fn creature(&mut self, _: u32) -> Option<(Vec3, Vec3)> {
            None
        }

        fn bump_friends(&mut self, _: u32, _: Vec3, _: Vec3) -> Checked<bool> {
            Ok(false)
        }

        fn door_animation(&mut self, _: u32) -> Option<u32> {
            None
        }

        fn post_blocked(&mut self, door: u32, walker: u32) {
            self.calls.push(format!("blocked {door:#x} {walker:#x}"));
        }

        fn plot_path_around(&mut self, _: u32, _: u32) -> Checked<(i32, u32)> {
            Err(Bad)
        }

        fn set_way_round(&mut self, _: u32, _: u32) {}

        fn pause(&mut self) {}

        fn set_animation(&mut self, animation: u32) {
            if let Some(held) = animation_after(self, animation) {
                self.animation = held;
            }
        }

        fn player_creature(&mut self) -> u32 {
            INVALID
        }

        fn combat_message(&mut self) {}

        fn subareas_crossed(&mut self, _: Vec3, _: Vec3) {}

        fn walk_speed(&mut self) -> f32 {
            0.0
        }

        fn run_speed(&mut self) -> f32 {
            0.0
        }

        fn set_speed(&mut self, _: f32) {}

        fn fast_walk(&self) -> bool {
            false
        }

        fn walk_begins(&mut self) {}

        fn walk_ends(&mut self) {}

        fn close_gui_panels(&mut self) {}

        fn update_subareas(&mut self, _: Vec3) {}

        fn set_position(&mut self, position: Vec3) {
            self.calls.push(format!("position {position:?}"));
            self.position = position;
        }

        fn set_orientation(&mut self, _: Vec3) {}

        fn party_follow(&mut self, _: Vec3, _: Vec3) {}

        fn target(&mut self, _: u32) -> Target {
            Target::Other
        }

        fn in_use_range(&mut self, _: u32) -> Checked<bool> {
            Ok(false)
        }

        fn post_clicked(&mut self, walker: u32, target: u32) {
            self.calls.push(format!("clicked {walker:#x} {target:#x}"));
        }

        fn reset_at_end_of_path(&mut self) {
            self.calls.push("reset at end".into());
        }

        fn step(&mut self, _: u32, _: Vec3, _: Vec3) -> Checked<Step> {
            Err(Bad)
        }
    }

    impl AnimationWorld for Mock {
        fn dead(&mut self) -> u32 {
            0
        }

        fn party_member(&mut self) -> bool {
            self.party
        }

        fn current_hit_points(&mut self) -> i16 {
            self.hit_points
        }

        fn max_hit_points(&mut self) -> i16 {
            self.max_hit_points
        }

        fn ambient_state(&mut self) -> u8 {
            0
        }

        fn in_combat(&mut self) -> bool {
            self.in_combat
        }

        fn injured_anim_disabled(&mut self) -> bool {
            false
        }

        fn shows_injured_gait(&mut self) -> bool {
            self.client_shows_gait
        }

        fn stealthed(&mut self) -> bool {
            false
        }

        fn has_feat(&mut self, _: u32) -> bool {
            false
        }
    }

    impl MoveWorld for Mock {
        fn client_steered(&mut self) -> bool {
            self.steered
        }

        fn movement_state(&mut self) -> u32 {
            self.state
        }

        fn set_movement_state(&mut self, state: u32) {
            self.state = state;
        }

        fn has_request(&mut self) -> bool {
            true
        }

        fn forced_walk(&mut self) -> u32 {
            0
        }

        fn mobile(&mut self) -> bool {
            true
        }

        fn last_attack_target(&mut self) -> u32 {
            INVALID
        }

        fn ignores_creatures(&mut self) -> bool {
            false
        }

        fn walker_area(&mut self) -> Option<u32> {
            self.area
        }

        fn area_field(&mut self) -> u32 {
            self.area.unwrap_or(INVALID)
        }

        fn set_running(&mut self, running: bool) {
            self.running = Some(running);
        }

        fn set_1138(&mut self, _: u32) {}

        fn set_walking_to(&mut self, id: u32) {
            self.calls.push(format!("walking to {id:#x}"));
        }

        fn start_walk_clock(&mut self) {
            self.calls.push("clock".into());
        }

        fn activity(&mut self, kind: u32) {
            self.calls.push(format!("activity {kind}"));
        }

        fn walk_inputs(&mut self) -> (u32, f32) {
            (0, 1.0)
        }

        fn move_target(&mut self, _: u32) -> Checked<MoveTarget> {
            Ok(self.target)
        }

        fn trigger_point(&mut self, _: u32, _: Vec3) -> Checked<Vec3> {
            Ok([0.0; 3])
        }

        fn use_point(&mut self, _: u32) -> Checked<(Vec3, f32)> {
            Ok(self.use_point)
        }

        fn in_use_range_by(&mut self, target: u32, extra: f32) -> Checked<bool> {
            self.calls.push(format!("in use range {target:#x} {extra}"));
            Ok(self.in_use_range)
        }

        fn party_formation(&mut self) -> Checked<(Vec3, [f32; 4])> {
            Ok(self.formation)
        }

        fn rotation_shortcut(&mut self) -> bool {
            true
        }

        fn world_time(&mut self) -> (u32, u32) {
            self.now
        }

        fn compare_world_times(&mut self, a: (u32, u32), b: (u32, u32)) -> i32 {
            match a.cmp(&b) {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            }
        }

        fn add_world_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
            Some((a.0 + b.0, a.1 + b.1))
        }

        fn reset_grid_search(&mut self) {
            self.calls.push("reset grid".into());
        }

        fn reset_waypoints(&mut self) {
            self.calls.push("reset waypoints".into());
        }

        fn reset_inter_tile_search(&mut self) {
            self.calls.push("reset inter-tile".into());
        }

        fn path_budget(&mut self) -> u32 {
            1000
        }

        fn path_step(&mut self, budget: u32) -> Checked<u32> {
            self.calls.push(format!("path step {budget}"));
            Ok(self.path)
        }

        fn force_move_to_point(&mut self, area: u32, goal: Vec3, target: u32) {
            self.calls.push(format!("force {area:#x} {goal:?} {target:#x}"));
        }

        fn add_move_to_front(&mut self, action: &MoveAction) {
            self.calls.push(format!(
                "again {:?} area {:#x} target {:#x} range {} deadline {:?} bit 9 {} bit 10 {}",
                action.goal, action.area, action.target, action.range, action.deadline, action.bit_9, action.bit_10
            ));
        }

        fn add_pathfinding_wait(&mut self, group: u16, seconds: f32) {
            self.calls.push(format!("wait {group} {seconds}"));
        }

        fn terminate_client_path(&mut self, client_id: u32) {
            self.calls.push(format!("terminate {client_id}"));
        }

        fn rand(&mut self) -> i32 {
            self.roll
        }

        fn no_jump_on_failure(&mut self) -> bool {
            false
        }

        fn line_of_sight(&mut self, _: Vec3, _: Vec3) -> Checked<bool> {
            Ok(true)
        }

        fn safe_point(&mut self, _: Vec3) -> Checked<bool> {
            Ok(self.safe)
        }

        fn safe_location(&mut self, point: Vec3, _: f32, _: bool) -> Checked<Option<Vec3>> {
            Ok(Some(point))
        }

        fn walk_update(&mut self) -> Checked<u32> {
            self.calls.push("walk".into());
            Ok(self.walk)
        }

        fn quick_walk(&mut self, restart: u32) -> Checked<u32> {
            self.calls.push(format!("quick walk {restart}"));
            Ok(self.walk)
        }
    }

    /// A node with the goal, its area, the target and the flags, and the stop distance.
    pub(crate) fn node(goal: Vec3, area: u32, target: u32, flags: u32, range: f32) -> MoveNode {
        let mut params = [0u32; PARAMS];
        params[..3].copy_from_slice(&goal.map(f32::to_bits));
        params[3] = area;
        params[4] = target;
        params[5] = flags;
        params[6] = range.to_bits();
        MoveNode { group: 3, count: 13, params }
    }

    #[test]
    fn a_new_goal_starts_the_request_and_a_path_found_starts_the_walk() {
        let mut w = Mock::new();
        let mut n = node([20.0, 10.0, 0.0], 0x100, INVALID, 1, 2.0);
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(IN_PROGRESS));
        assert_eq!((w.f(field::GOAL), w.info[field::GOAL_AREA / 4], w.f(field::STOP_SHORT)), (20.0, 0x100, 2.0));
        assert_eq!((w.info[field::STEP_TOLERANCE / 4], w.f(field::START), w.info[NEW_REQUEST / 4], w.info[field::DONE / 4]), (4, 10.0, 1, 0));
        assert_eq!((w.info[field::CREATURE / 4], w.info[walk_field::TARGET / 4], w.info[walk_field::WALK_INDEX / 4]), (0x42, INVALID, 0));
        assert_eq!((w.animation, w.running, w.state), (animation::RUN, Some(true), u32::MAX));
        assert_eq!(w.calls, ["path step 1000", "walking to 0x7f000000", "activity 8", "walk"]);
    }

    #[test]
    fn a_path_already_found_is_walked_and_a_client_steered_one_left_to_the_client() {
        let mut w = Mock::new();
        w.info[field::GOAL / 4] = 20.0f32.to_bits();
        w.info[field::GOAL / 4 + 1] = 10.0f32.to_bits();
        w.info[field::GOAL_AREA / 4] = 0x100;
        w.info[field::DONE / 4] = 1;
        let mut n = node([20.0, 10.0, 0.0], 0x100, INVALID, 0, 0.0);
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(IN_PROGRESS));
        assert_eq!((w.animation, w.state), (animation::WALK, 0));
        assert_eq!(w.calls, ["clock", "activity 8", "walk"]);
        // Steered by the client: the movement state 0 (walking) leaves it alone.
        let mut w = Mock::new();
        w.steered = true;
        w.state = 0;
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(IN_PROGRESS));
        assert!(w.calls.is_empty());
    }

    /// A party member the client steers, with a path already found.
    fn steered_party_member(hit_points: i16, max_hit_points: i16) -> Mock {
        let mut w = Mock::new();
        w.party = true;
        w.steered = true;
        w.hit_points = hit_points;
        w.max_hit_points = max_hit_points;
        w.info[field::GOAL / 4] = 20.0f32.to_bits();
        w.info[field::GOAL / 4 + 1] = 10.0f32.to_bits();
        w.info[field::GOAL_AREA / 4] = 0x100;
        w.info[field::DONE / 4] = 1;
        w
    }

    #[test]
    fn an_injured_party_member_is_stored_the_injured_gait() {
        for (flags, plain, injured) in [(0u32, animation::WALK, 0x276d), (1, animation::RUN, 0x276e)] {
            let mut n = node([20.0, 10.0, 0.0], 0x100, INVALID, flags, 0.0);
            // 5 of 40 hit points: the arena's walkers 0x2, 0x6 and 0xa.
            let mut w = steered_party_member(5, 40);
            assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(IN_PROGRESS));
            assert_eq!(w.animation, injured);
            assert_ne!(w.animation, plain);
            // A client that shows no injured gait (its camera mode 5 and this the lead character),
            // and a creature at a fifth or above, hold the plain one.
            let mut w = steered_party_member(5, 40);
            w.client_shows_gait = false;
            assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(IN_PROGRESS));
            assert_eq!(w.animation, plain);
            let mut w = steered_party_member(8, 40);
            assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(IN_PROGRESS));
            assert_eq!(w.animation, plain);
        }
    }

    /// The same creature when the pathfinder finds the path (the arena's lines with the goal
    /// still to find: `request done 0`, then QuickWalk).
    #[test]
    fn an_injured_walker_whose_path_is_just_found_is_stored_the_injured_gait() {
        for (flags, injured) in [(0u32, 0x276d), (1, 0x276e)] {
            let mut w = Mock::new();
            w.party = true;
            w.steered = true;
            w.hit_points = 3;
            w.max_hit_points = 30;
            let mut n = node([20.0, 10.0, 0.0], 0x100, INVALID, flags, 0.0);
            assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(IN_PROGRESS));
            assert_eq!(w.animation, injured);
            assert_eq!(w.running, Some(flags != 0));
            assert!(w.calls.contains(&"quick walk 1".to_string()));
        }
    }

    /// The arena's line for walker 0x30a (a creature in combat, its target in use range): READY
    /// is stored as PAUSE, the game 0x2711 where Rust had 0x2710.
    #[test]
    fn ready_in_combat_is_stored_as_pause() {
        let creature = MoveTarget::Creature { position: [12.0, 10.0, 0.0], area: Some(0x100), bound: (0, [0.0; 3]) };
        let mut w = Mock::new();
        w.in_combat = true;
        w.target = creature;
        w.use_point = ([12.0, 10.0, 0.0], 1.4);
        w.in_use_range = true;
        let mut n = node([12.0, 10.0, 0.0], 0x100, 0x30e, 1, 1.2);
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(COMPLETE));
        assert_eq!(w.animation, animation::PAUSE);
        w.in_combat = false;
        w.animation = animation::RUN;
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(COMPLETE));
        assert_eq!(w.animation, READY);
    }

    #[test]
    fn no_path_waits_two_to_four_seconds_from_where_it_stands() {
        let mut w = Mock::new();
        w.path = PATH_FAILED;
        let mut n = node([20.0, 10.0, 0.0], 0x100, INVALID, 2, 0.0);
        n.params[7] = 0x1234;
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(FAILED));
        // 12345 % 100 = 45: 45 / 50 + 2 as a double, stored.
        let seconds = (45.0f64 / 50.0 + 2.0) as f32;
        assert_eq!(w.calls, ["path step 1000".to_string(), "terminate 4660".into(), format!("wait 3 {seconds}")]);
        assert_eq!((w.f(field::GOAL), w.info[CLIENT_PATH / 4], w.animation), (10.0, 0x34, READY));
        // With a deadline it jumps there.
        let mut w = Mock::new();
        w.path = PATH_FAILED;
        n.params[11] = 9;
        n.params[12] = 1;
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(COMPLETE));
        assert_eq!(w.position, [20.0, 10.0, 0.0]);
    }

    #[test]
    fn deadlines_and_timeouts() {
        // A deadline passed: the jump.
        let mut w = Mock::new();
        let mut n = node([20.0, 10.0, 0.0], 0x100, INVALID, 0, 0.0);
        n.params[11] = 5;
        n.params[12] = 900;
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(COMPLETE));
        assert_eq!(w.calls, ["force 0x100 [20.0, 10.0, 0.0] 0x7f000000"]);
        assert_eq!(w.state, 1);
        // A timeout: the move again with the deadline it makes.
        let mut w = Mock::new();
        w.info[DEADLINE_SET / 4] = 1;
        let mut n = node([20.0, 10.0, 0.0], 0x100, INVALID, 4 | 0x400, 0.0);
        n.params[8] = 2.5f32.to_bits();
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(COMPLETE));
        assert_eq!(w.calls, ["again [20.0, 10.0, 0.0] area 0x100 target 0x7f000000 range 0 deadline (5, 3500) bit 9 0 bit 10 1"]);
        assert_eq!((w.info[DEADLINE_SET / 4], w.info[walk_field::STOP_BY_SIGHT / 4], w.state), (0, 1, 1));
    }

    #[test]
    fn already_there_it_is_put_on_the_goal_if_that_is_safe() {
        let mut w = Mock::new();
        let mut n = node([10.05, 10.0, 0.0], 0x100, INVALID, 0, 0.0);
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(COMPLETE));
        assert_eq!(w.calls, ["position [10.05, 10.0, 0.0]"]);
        // SetAnimation(PAUSE) of a creature out of combat is stored as READY (the tour's three
        // lines: game 0x2710, Rust 0x2711), and of one in combat as PAUSE.
        assert_eq!(w.animation, READY);
        let mut w = Mock::new();
        w.in_combat = true;
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(COMPLETE));
        assert_eq!(w.animation, animation::PAUSE);
        let mut w = Mock::new();
        w.safe = false;
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(COMPLETE));
        assert!(w.calls.is_empty());
    }

    #[test]
    fn targets() {
        let creature = |x: f32| MoveTarget::Creature { position: [x, 10.0, 0.0], area: Some(0x100), bound: (0, [0.0; 3]) };
        // A creature in use range: done.
        let mut w = Mock::new();
        w.target = creature(12.0);
        w.use_point = ([12.0, 10.0, 0.0], 1.4);
        w.in_use_range = true;
        let mut n = node([12.0, 10.0, 0.0], 0x100, 0x77, 0, 0.0);
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(COMPLETE));
        assert_eq!(w.calls, ["in use range 0x77 -1.4", "reset at end"]);
        assert_eq!((w.f(TARGET_AT), w.state, w.animation), (12.0, 1, READY));
        // A creature that moved off far from the goal: the move again for it.
        let mut w = Mock::new();
        w.target = creature(40.0);
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(COMPLETE));
        assert_eq!(w.calls, ["again [40.0, 10.0, 0.0] area 0x100 target 0x77 range 0 deadline (0, 0) bit 9 0 bit 10 0"]);
        // In formation: the point offset from the party's, the target dropped.
        let mut w = Mock::new();
        w.target = creature(40.0);
        w.formation = ([30.0, 10.0, 0.0], [1.0, 0.0, 0.0, 0.0]);
        n.params[9] = 1.0f32.to_bits();
        n.params[10] = (-1.0f32).to_bits();
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(COMPLETE));
        assert_eq!(w.calls, ["again [31.0, 9.0, 0.0] area 0x100 target 0x7f000000 range 0 deadline (0, 0) bit 9 0 bit 10 0"]);
        // A closed linked door in use range: its blocked event, still in progress.
        let mut w = Mock::new();
        w.target = MoveTarget::Door { position: [11.0, 10.0, 0.0], linked: true, open: 0 };
        w.in_use_range = true;
        let mut n = node([11.0, 10.0, 0.0], 0x100, 0x88, 0, 0.0);
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(IN_PROGRESS));
        assert_eq!(w.calls, ["in use range 0x88 0", "blocked 0x88 0x42"]);
        // An unlinked placeable: the move again for its use point (bit 9 set), once.
        let mut w = Mock::new();
        w.target = MoveTarget::Placeable { position: [15.0, 10.0, 0.0] };
        w.use_point = ([14.0, 10.0, 0.0], 1.0);
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(COMPLETE));
        assert_eq!(w.calls, ["again [14.0, 10.0, 0.0] area 0x100 target 0x88 range 1 deadline (0, 0) bit 9 1 bit 10 0"]);
        n.params[5] = 0x200;
        let mut w = Mock::new();
        w.target = MoveTarget::Placeable { position: [15.0, 10.0, 0.0] };
        w.path = IN_PROGRESS;
        assert_eq!(ai_action_move_to_point(&mut w, &mut n), Ok(IN_PROGRESS));
        assert_eq!(w.calls, ["path step 1000"]);
    }

    #[test]
    fn no_rotation_leaves_the_offset_and_a_quarter_turn_turns_it() {
        assert_eq!(rotate([1.0, 0.0, 0.0, 0.0], [1.0, 2.0, 0.0]), [1.0, 2.0, 0.0]);
        // 90 degrees about z: (cos 45, 0, 0, sin 45).
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let v = rotate([h, 0.0, 0.0, h], [1.0, 0.0, 0.0]);
        assert!(v[0].abs() < 1e-6 && (v[1] - 1.0).abs() < 1e-6 && v[2] == 0.0, "{v:?}");
    }

    #[test]
    fn the_rotation_keeps_its_sums_as_doubles() {
        // The products are stored; the row's terms are summed unrounded.
        let q = [0.3f32, 0.1, 0.7, 0.2];
        let o = [1.3f32, -2.7, 0.0];
        let p = |a: f32, b: f32| f64::from((f64::from(a) * f64::from(b)) as f32);
        let x = f64::from(o[1]) * ((p(q[1], q[2]) - p(q[3], q[0])) * 2.0) + f64::from(o[0]) * (1.0 - (p(q[3], q[3]) + p(q[2], q[2])) * 2.0);
        assert_eq!(rotate(q, o)[0], (0.0 + x) as f32);
    }
}
