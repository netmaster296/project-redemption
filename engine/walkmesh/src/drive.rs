//! The player's keyboard and analogue drive, rewritten from the engine (not the swoop minigame):
//!
//! The client sends where it thinks the creature stands (x, y), the camera's heading in tenths
//! of a degree, its path id and the keys held (`flag`): forward 1, backward 2 (both: run)
//! strafe left 4 and right 8, turn left 0x10 and right 0x20. The action, on its first run (its
//! seventh parameter set), turns the creature to the heading (cos and sin of the angle; a
//! turn key rotates the heading and the way by 30 degrees), puts it at the client's point when
//! it stands more than half a metre away (a safe location within 0.5), and plans one step of
//! 400 ms ahead: where the keys point at the walking or running speed (0.8 m strafing). A
//! straight line there that TestDirectLine passes is the step; else the point is halved back
//! towards the creature until one passes (5 halvings to 0.005); and when none does, the way is
//! bent towards either side, 15 times, keeping the side that passes nearest the way (the step
//! shortened by how far it turned, at least a quarter). No step: the client's path is ended, the
//! creature stands (READY) and the action fails. A step: the request's single smoothed point is
//! it. Every run then picks the animation for the keys, and walks the elapsed
//! milliseconds towards the point (the speeds are millimetres a second; a strafe animation goes
//! at 1600.0001 of them), stopping at a creature in the way (fails) or at an open linked door it crosses (the
//! door is clicked; fails). At the point, a drive with steps left (the sixth parameter, 2 from
//! the client) queues another at the creature's place and heading; otherwise the creature stands.
//!
//! The world is `DriveWorld`: the runtime over the game's creature (`drive = shadow`), tsl-sim over
//! its own, walkmesh-reference over a creature it lays out in memory for the game's code. The
//! walkmesh and object queries (ComputeSafeLocation, ComputeHeight, NoCreaturesOnLine
//! TestDirectLine) are this crate's own over the world's rooms and objects; what reaches the
//! rest of the game (the position and facing written, the animation, BumpFriends, the client's
//! path, the queue, the GUI, the subareas, the door's event) is a world call made where the
//! engine makes it.

use crate::area::{DirectLine, DirectLineObjects, Rooms, compute_height, test_direct_line};
use crate::geometry::{add, box_intersect, dot, normalize, r, scale, sub, w};
use crate::mesh::{Bad, Checked};
use crate::move_to_point::rotate;
use crate::pathfind::{field, ftol};
use crate::safe::{AreaObjects, CreatureTest, Walker, compute_safe_location, no_creatures_on_line};
use crate::statics::Statics;
use crate::Vec3;

pub const IN_PROGRESS: u32 = 1;
pub const COMPLETE: u32 = 2;
pub const FAILED: u32 = 3;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// The action's type.
pub const ACTION_DRIVE: u32 = 0x33;

/// The keys in the action's flag word (its fifth parameter, the client's second byte).
pub mod key {
    pub const FORWARD: u32 = 1;
    pub const BACKWARD: u32 = 2;
    /// Forward and backward together: running.
    pub const RUN: u32 = 3;
    pub const STRAFE_LEFT: u32 = 4;
    pub const STRAFE_RIGHT: u32 = 8;
    pub const TURN_LEFT: u32 = 0x10;
    pub const TURN_RIGHT: u32 = 0x20;
}

/// The animations the handler asks the virtual at 0x7c for.
pub mod animation {
    pub const READY: u32 = 10000;
    pub const WALK: u32 = 0x2712;
    pub const WALK_BACKWARDS: u32 = 0x2713;
    pub const RUN: u32 = 0x2714;
    /// Strafing without walking: moves these at 1.6 m/s.
    pub const STRAFE_LEFT: u32 = 0x275e;
    pub const STRAFE_RIGHT: u32 = 0x275f;
    pub const WALK_LEFT: u32 = 0x2764;
    pub const WALK_RIGHT: u32 = 0x2765;
    pub const RUN_LEFT: u32 = 0x2766;
    pub const RUN_RIGHT: u32 = 0x2767;
}

pub mod drive_field {
    /// Set to 1 with the step.
    pub const STATE: usize = 0x00;
    /// The client's path id.
    pub const CLIENT_PATH: usize = 0x28;
    /// The walking creature's id.
    pub const CREATURE: usize = 0x2c;
    /// The target (OBJECT_INVALID): the first ignored id.
    pub const TARGET: usize = 0x30;
    /// The goal, the step's end (three floats).
    pub const GOAL: usize = 0x5c;
    /// The area's id.
    pub const AREA: usize = 0x70;
    /// Where the step starts (three floats).
    pub const START: usize = 0x74;
    pub const WORD_84: usize = 0x84;
    /// The walk's index into the smoothed path.
    pub const WALK_INDEX: usize = 0x9c;
}
use drive_field::*;

const STEP_MS: f64 = 400.0;
const MICRO: f64 = 1_000_000.0;
const DEG_TO_RAD: f64 = 0.017_453_292_384_743_69;
const TENTHS: f64 = 10.0;
const RAD_TO_DEG: f64 = 57.295_776_367_187_5;
const FULL_TURN: f64 = 360.0;
/// A strafe alone: the step is 0.8 m (a float, taken as the step itself, not scaled
/// like the speeds).
const STRAFE_SPEED: f32 = 0.8;
const STRAFE_RATE: f32 = f32::from_bits(0x44c8_0001);
/// The client's point is taken when the creature stands farther than this squared.
const SNAP_SQUARED: f64 = 0.25;
/// ComputeSafeLocation's range for it.
const SNAP_RANGE: f32 = 0.5;
/// The halving search: from half way, a quarter at first, until the
/// step is no more than 0.005.
const HALF: f32 = 0.5;
const QUARTER: f32 = 0.25;
const SEARCH_END: f64 = 0.004_999_999_888_241_291;
/// The side search's turns.
const SIDE_TURNS: i32 = 15;
const LEAST_FACTOR: f64 = 0.25;
const DOOR_LIFT: f64 = 0.5;

/// YawPitchRoll(30, 0, 0) and YawPitchRoll(-30, 0, 0) (the yaws at and
/// ), (w, x, y, z) as the engine builds them (walkmesh-reference `--drive` pins the bits).
pub const TURN_LEFT_Q: [f32; 4] = [f32::from_bits(0x3f77_46ea), 0.0, 0.0, f32::from_bits(0x3e84_83ee)];
pub const TURN_RIGHT_Q: [f32; 4] = [f32::from_bits(0x3f77_46ea), 0.0, 0.0, f32::from_bits(0xbe84_83ee)];

/// The action node as the handler reads it: its group and its first seven parameters
/// from, a word each (floats as their bits): the client's x and y, the heading in tenths
/// of a degree, the client's path id, the keys, the steps left and "fresh" (set by
/// AddDriveAction, cleared by the first run).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriveNode {
    pub group: u16,
    pub params: [u32; 7],
}

/// The node's parameters.
pub mod param {
    pub const X: usize = 0;
    pub const Y: usize = 1;
    pub const ANGLE: usize = 2;
    pub const CLIENT_PATH: usize = 3;
    pub const KEYS: usize = 4;
    /// The steps left (AbortDriveControl sets it to 0).
    pub const STEPS: usize = 5;
    pub const FRESH: usize = 6;
}

/// CSWSCreature::AddDriveAction's arguments: the group, the point (x and y are queued), the
/// heading (a word, zero-extended), the client's path id, the keys and the steps left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DriveAction {
    pub group: u16,
    pub point: Vec3,
    pub angle: u16,
    pub client_path: u32,
    pub keys: u32,
    pub steps: u32,
}

/// What the drive asks of the game.
pub trait DriveWorld {
    type Rooms: Rooms;
    /// The area's objects: the x-sorted list and its creatures, and its doors' and placeables'
    /// static boxes.
    type Objects: AreaObjects + Statics;
    fn rooms(&self) -> &Self::Rooms;
    fn objects(&self) -> &Self::Objects;
    /// surfacemat.2da's "Walk" (ComputeSafeLocation's PositionWalkable).
    fn surface_walk(&self, material: u32) -> Option<i32>;

    // --- the creature ------------------------------------------------------------------------

    /// The virtual at 0x94 (GetDead).
    fn dead(&mut self) -> u32;
    /// : a member of the party (its hit points are asked).
    fn party_member(&mut self) -> bool;
    /// The virtual at 0x9c with 0 (GetCurrentHitPoints), a short.
    fn current_hit_points(&mut self) -> i16;
    /// CSWSObject::GetArea: whether the creature is in an area.
    fn in_area(&mut self) -> bool;
    /// +4.
    fn id(&mut self) -> u32;
    /// the area's id.
    fn area_id(&mut self) -> u32;
    fn position(&mut self) -> Vec3;
    fn facing(&mut self) -> Vec3;
    /// : the animation SetAnimation left.
    fn animation(&mut self) -> u32;
    /// : the milliseconds the AI update gives the walk.
    fn elapsed(&mut self) -> u32;
    /// (set: no backward key, and running is walking).
    fn flag_ff0(&mut self) -> u32;
    /// the drive's speed factor, and a write to it.
    fn factor(&mut self) -> f32;
    fn set_factor(&mut self, factor: f32);
    /// written (1 while driving).
    fn set_driving(&mut self, value: u32);
    fn walk_speed(&mut self) -> f32;
    fn run_speed(&mut self) -> f32;
    /// A word of the creature's CPathfindInformation, and a write to one.
    fn info(&self, offset: usize) -> u32;
    fn set_info(&mut self, offset: usize, value: u32);
    fn drive_point(&mut self) -> Checked<Option<[f32; 2]>>;
    /// allocator(8) holding `point`, stored (the old block is not freed).
    fn set_drive_point(&mut self, point: [f32; 2]);
    /// The area's walking creature as TestDirectLine reads it; None when it is null.
    fn area_walker(&mut self) -> Option<Walker>;
    /// ComputeSafeLocation pointed the area's walking creature at this creature's request.
    fn area_walker_is_own(&mut self);

    // --- the game around it ---------------------------------------------------------------------

    /// CSWSObject::SetPosition(position, 1, 1, 0) and SetOrientation(facing).
    fn set_position(&mut self, position: Vec3);
    fn set_orientation(&mut self, facing: Vec3);
    /// The virtual at 0x7c (CSWSCreature::SetAnimation).
    fn set_animation(&mut self, animation: u32);
    /// CServerExoApp::GetCreatureByGameObjectID: whether there is such a creature.
    fn creature_exists(&mut self, id: u32) -> bool;
    /// CSWSCreature::BumpFriends(friend, from, to) (its answer is not read).
    fn bump_friends(&mut self, friend: u32, from: Vec3, to: Vec3);
    /// CSWSCreature::TerminateClientSidePath(path).
    fn terminate_client_path(&mut self, path: u32);
    /// The queue: CSWSObject::AddAction(0x33, group, ...) with the seven parameters
    /// (`add_drive_action` makes the call).
    fn queue_drive(&mut self, group: u16, params: [u32; 7]);
    /// CSWSCreature::AutoCloseGUIPanels(1).
    fn close_gui_panels(&mut self);
    /// CSWSCreature::UpdateSubareasOnMoveTo(from, to, 0, null, 1): the crossing worked out, with
    /// transitions.
    fn update_subareas(&mut self, from: Vec3, to: Vec3);
    /// on the area: the door a step crosses (OBJECT_INVALID: none). `door_crossed`
    /// is the standalone flow, over the world's door placements.
    fn door_crossed(&mut self, from: Vec3, to: Vec3) -> Checked<u32>;
    /// GetDoorByGameObjectID: None for no door, else CSWSDoor::GetIsLinked and.
    fn door(&mut self, id: u32) -> Option<(bool, u8)>;
    /// AddEventDeltaTime(0, 0, creature, door, 10, CScriptEvent(0x1e) with the creature as its
    /// object): the creature clicked the door.
    fn post_clicked(&mut self, creature: u32, door: u32);

    /// CSWSCreature::AddDriveAction as the handler calls it: this crate's, unless the world
    /// answers it otherwise (the runtime calls the game's address).
    fn add_drive_action(&mut self, action: DriveAction) -> bool {
        add_drive_action(self, action)
    }

    /// as the handler calls it: this crate's, unless the world answers it otherwise.
    fn step_along(&mut self, run: bool) -> Checked<u32> {
        step_along(self, run)
    }
}

/// The creature's own request as the area's tests read it.
fn own_walker<W: DriveWorld + ?Sized>(world: &W) -> Walker {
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

fn info_f<W: DriveWorld + ?Sized>(world: &W, offset: usize) -> f32 {
    f32::from_bits(world.info(offset))
}

/// CSWSArea::ComputeHeight(point, 0, 0, 0), as a float.
fn height<W: DriveWorld + ?Sized>(world: &W, point: Vec3) -> Checked<f32> {
    Ok(compute_height(world.rooms(), point, false, None)?.0)
}

/// TestDirectLine's tests as the drive meets them: the area's walking creature for the
/// creatures and the object left out, the radius the caller passes (the request's).
struct DriveLine<'a, O: AreaObjects + Statics> {
    objects: &'a O,
    walker: Walker,
    radius: f32,
}

impl<O: AreaObjects + Statics> DirectLineObjects for DriveLine<'_, O> {
    fn objects(&mut self, start: Vec3, end: Vec3, min_z: f32, max_z: f32) -> Checked<bool> {
        // TestDirectLine widens the heights by 1000 each way.
        let (low, high) = (r(w(min_z) - 1000.0), r(w(max_z) + 1000.0));
        Ok(crate::statics::no_non_walk_polys_detailed(self.objects, start, end, low, high, self.radius, &[], None, false)?.0)
    }

    fn creatures(&mut self, start: Vec3, end: Vec3) -> Checked<bool> {
        if self.walker.skip_creatures {
            return Ok(true);
        }
        if self.radius.is_nan() || self.radius <= 0.0 {
            return Ok(false);
        }
        Ok(no_creatures_on_line(self.objects, start, end, &self.walker, CreatureTest::DIRECT_LINE)?.blocker.is_none())
    }
}

/// CSWSArea::TestDirectLine(start, end, &radius, height, 0, null) == 1. A null walking creature
/// is read through by the engine (a crash): declined.
fn direct<W: DriveWorld + ?Sized>(world: &mut W, start: Vec3, end: Vec3, radius: f32, height: f32) -> Checked<bool> {
    let walker = world.area_walker().ok_or(Bad)?;
    let mut line = DriveLine { objects: world.objects(), walker, radius };
    Ok(test_direct_line(world.rooms(), start, end, radius, height, &mut line)? == DirectLine::Clear)
}

pub fn heading(angle: i32) -> [f32; 2] {
    let radians = (angle as f64 / TENTHS) * DEG_TO_RAD;
    [radians.cos() as f32, radians.sin() as f32]
}

/// The heading the drive queues for its next step: atan2(facing.y, facing.x) times
/// 57.2957763671875, plus 360 when negative, truncated, times ten, as a word.
pub fn requeued_angle(facing: Vec3) -> u16 {
    let mut degrees = (facing[1] as f64).atan2(facing[0] as f64) * RAD_TO_DEG;
    // `fldz; fcomp; test ah, 0x41; jne`: added only below 0.
    if degrees < 0.0 {
        degrees += FULL_TURN;
    }
    ftol(degrees).wrapping_mul(10) as u16
}

/// The 30-degree turn.
fn turn(q: [f32; 4], v: Vec3) -> Vec3 {
    if q[0] == 1.0 || q[0] == -1.0 { v } else { rotate(q, v) }
}

/// The animation for the keys.
pub fn keys_animation(keys: u32) -> (u32, bool) {
    use animation::*;
    let left = keys & key::STRAFE_LEFT != 0;
    let right = keys & key::STRAFE_RIGHT != 0;
    let mut anim = if left {
        STRAFE_LEFT
    } else if right {
        STRAFE_RIGHT
    } else {
        RUN
    };
    let mut run = false;
    if keys & key::RUN == key::RUN {
        run = true;
        anim = if left {
            RUN_LEFT
        } else if right {
            RUN_RIGHT
        } else {
            RUN
        };
    } else if keys & key::FORWARD != 0 {
        anim = if left {
            WALK_LEFT
        } else if right {
            WALK_RIGHT
        } else {
            WALK
        };
    } else if keys & key::BACKWARD != 0 {
        anim = WALK_BACKWARDS;
    }
    (anim, run)
}

/// CSWSCreature::AddDriveAction: nothing (0) for a creature in no area; else the
/// action queued with the backward key dropped for a creature with set, 1.
pub fn add_drive_action<W: DriveWorld + ?Sized>(world: &mut W, action: DriveAction) -> bool {
    if !world.in_area() {
        return false;
    }
    let mut keys = action.keys;
    if world.flag_ff0() != 0 {
        keys &= 0xfffd;
    }
    let params = [action.point[0].to_bits(), action.point[1].to_bits(), u32::from(action.angle), action.client_path, keys, action.steps, 1];
    world.queue_drive(action.group, params);
    true
}

/// What the first run sets up: the step's end, or None when no step passes.
fn plan_step<W: DriveWorld + ?Sized>(world: &mut W, node: &mut DriveNode, keys: u32, steps: i32) -> Checked<Option<(Vec3, f32)>> {
    let p = node.params;
    let [c, s] = heading(p[param::ANGLE] as i32);
    let mut facing: Vec3 = [c, s, 0.0];
    let mut speed = 0.0f32;
    let mut factor = 1.0f32;
    let mut way: Vec3 = [0.0; 3];
    let plus = |a: Vec3, b: Vec3| -> Vec3 { std::array::from_fn(|i| r(w(a[i]) + w(b[i]))) };
    let minus = |a: Vec3, b: Vec3| -> Vec3 { std::array::from_fn(|i| r(w(a[i]) - w(b[i]))) };
    if keys & key::STRAFE_LEFT != 0 {
        way = plus(way, [-s, c, 0.0]);
        speed = STRAFE_SPEED;
    } else if keys & key::STRAFE_RIGHT != 0 {
        way = plus(way, [s, -c, 0.0]);
        speed = STRAFE_SPEED;
    }
    let ahead = |rate: f32| r(w(rate) * STEP_MS / MICRO);
    if keys & key::RUN == key::RUN {
        way = plus(way, facing);
        speed = ahead(world.run_speed());
    } else if keys & key::FORWARD != 0 {
        way = plus(way, facing);
        speed = ahead(world.walk_speed());
    } else if keys & key::BACKWARD != 0 {
        way = minus(way, facing);
        speed = ahead(world.walk_speed());
    }
    let q = if keys & key::TURN_LEFT != 0 {
        Some(TURN_LEFT_Q)
    } else if keys & key::TURN_RIGHT != 0 {
        Some(TURN_RIGHT_Q)
    } else {
        None
    };
    if let Some(q) = q {
        way = turn(q, way);
        facing = turn(q, facing);
    }
    let facing = normalize(facing);
    world.set_orientation(facing);
    let way = normalize(way);

    // The client's point when the creature stands more than half a metre from it.
    let client: Vec3 = [f32::from_bits(p[param::X]), f32::from_bits(p[param::Y]), 0.0];
    let off = sub(client, world.position());
    let mut target = None;
    if w(dot(off, off)) > SNAP_SQUARED {
        world.area_walker_is_own();
        let me = own_walker(world);
        let found = compute_safe_location(world.rooms(), world.objects(), client, SNAP_RANGE, &me, false, |m| world.surface_walk(m))?;
        if let Some(at) = found {
            world.set_position(at);
            target = Some(at);
        }
    }
    let mut target = match target {
        Some(t) => t,
        None => world.position(),
    };
    let here = world.position();
    let start: Vec3 = [here[0], here[1], 0.0];
    let radius = info_f(world, field::RADIUS);
    let tall = info_f(world, field::HEIGHT);
    world.set_factor(1.0);
    let step = scale(way, speed);
    target = std::array::from_fn(|i| r(w(target[i]) + w(step[i])));
    target[2] = height(world, target)?;
    let me = own_walker(world);
    let here = world.position();
    let line = no_creatures_on_line(world.objects(), here, target, &me, CreatureTest::SAFE_LOCATION)?;
    // The out-parameter is a local the call may leave unwritten (a line along y starting inside
    // a creature's circle): the engine then reads stack leftovers; here nobody is bumped.
    if line.blocker.is_some()
        && let Some(friend) = line.out
        && friend != INVALID
        && world.creature_exists(friend)
    {
        let from = world.position();
        world.bump_friends(friend, from, target);
    }

    if direct(world, start, target, radius, tall)? {
        return Ok(Some((target, factor)));
    }
    // Halving back towards the creature.
    let mut reached = None;
    let mut fraction = HALF;
    let mut by = QUARTER;
    while w(by) > SEARCH_END {
        let here = world.position();
        let point = add(here, scale(sub(target, here), fraction));
        if direct(world, start, point, radius, tall)? {
            reached = Some(point);
            fraction = r(w(fraction) + w(by));
        } else {
            fraction = r(w(fraction) - w(by));
        }
        by = r(w(by) / 2.0);
    }
    if reached.is_some() && steps > 1 {
        node.params[param::STEPS] = (steps - 1) as u32;
    }
    if let Some(point) = reached {
        return Ok(Some((point, factor)));
    }
    // Bending the way to either side.
    let mut right = normalize([way[1], -way[0], 0.0]);
    let mut left = normalize(scale(right, -1.0));
    let mut left_far = way;
    let mut right_far = way;
    let (mut left_on, mut right_on) = (true, true);
    let (mut left_ok, mut right_ok) = (false, false);
    let mut turns = 0;
    while turns < SIDE_TURNS && (left_on || right_on) {
        let left_mid = normalize(add(left, left_far));
        let right_mid = normalize(add(right, right_far));
        if left_on {
            let point = add(world.position(), scale(left_mid, speed));
            left_ok = direct(world, start, point, radius, tall)?;
        }
        if right_on {
            let point = add(world.position(), scale(right_mid, speed));
            right_ok = direct(world, start, point, radius, tall)?;
        }
        if left_on {
            if left_ok {
                left = left_mid;
            } else {
                left_on = !right_ok;
                left_far = left_mid;
            }
        }
        if right_on {
            if right_ok {
                right = right_mid;
            } else {
                right_on = !left_ok;
                right_far = right_mid;
            }
        }
        turns += 1;
    }
    let chosen = if left_on == right_on {
        // `fcomp; test ah, 5; jp`: the right side unless the left is strictly nearer the way.
        if dot(way, right) < dot(way, left) { left } else { right }
    } else if left_on {
        left
    } else {
        right
    };
    factor = dot(way, chosen);
    if !(w(factor) > LEAST_FACTOR) {
        factor = QUARTER;
    }
    let point = add(world.position(), scale(chosen, r(w(speed) * w(factor))));
    if direct(world, start, point, radius, tall)? { Ok(Some((point, factor))) } else { Ok(None) }
}

/// CSWSCreature::AIActionDrive on `node`, whose parameters it may write (fresh
/// cleared on the first run; the steps left lowered when the halving search found the step).
pub fn ai_action_drive<W: DriveWorld + ?Sized>(world: &mut W, node: &mut DriveNode) -> Checked<u32> {
    if world.dead() == 1 {
        return Ok(FAILED);
    }
    if world.party_member() && world.current_hit_points() <= 0 {
        return Ok(FAILED);
    }
    let p = node.params;
    let client_path = p[param::CLIENT_PATH];
    let mut keys = p[param::KEYS];
    let steps = p[param::STEPS] as i32;
    if !world.in_area() {
        return Ok(FAILED);
    }
    world.set_driving(1);
    if world.flag_ff0() == 1 && keys & key::RUN == key::RUN {
        keys = keys & !key::RUN | key::FORWARD;
    }
    if p[param::FRESH] != 0 {
        world.set_factor(1.0);
        node.params[param::FRESH] = 0;
        match plan_step(world, node, keys, steps)? {
            None => {
                world.set_info(CLIENT_PATH, client_path);
                world.terminate_client_path(client_path);
                world.set_driving(0);
                world.set_animation(animation::READY);
                return Ok(FAILED);
            }
            Some((reached, factor)) => {
                world.set_factor(factor);
                world.set_info(field::SMOOTH_COUNT, 2);
                world.set_drive_point([reached[0], reached[1]]);
                world.set_info(STATE, 1);
                let id = world.id();
                world.set_info(CREATURE, id);
                world.set_info(TARGET, INVALID);
                world.set_info(WORD_84, 0);
                let area = world.area_id();
                world.set_info(AREA, area);
                for (i, c) in reached.iter().enumerate() {
                    world.set_info(GOAL + 4 * i, c.to_bits());
                }
                let here = world.position();
                for (i, c) in here.iter().enumerate() {
                    world.set_info(START + 4 * i, c.to_bits());
                }
                world.set_info(WALK_INDEX, 0);
                world.set_info(CLIENT_PATH, client_path);
            }
        }
    }
    let (anim, run) = keys_animation(keys);
    world.set_animation(anim);
    let answer = world.step_along(run)?;
    if answer == IN_PROGRESS {
        return Ok(answer);
    }
    if steps > 1 && answer == COMPLETE {
        let angle = requeued_angle(world.facing());
        let point = world.position();
        world.add_drive_action(DriveAction { group: node.group, point, angle, client_path, keys, steps: (steps - 1) as u32 });
        return Ok(answer);
    }
    world.set_driving(0);
    world.set_animation(animation::READY);
    Ok(answer)
}

/// : the drive's walk towards its point for the update's milliseconds. 1 with
/// none elapsed (nothing done) or on the way, 2 at the point, 3 for a request without a point
/// a creature in the way (nothing moved) or an open linked door crossed (clicked).
pub fn step_along<W: DriveWorld + ?Sized>(world: &mut W, run: bool) -> Checked<u32> {
    let elapsed = world.elapsed();
    if elapsed == 0 {
        return Ok(IN_PROGRESS);
    }
    let Some(point) = world.drive_point()? else { return Ok(FAILED) };
    let mut answer = IN_PROGRESS;
    let mut speed = if run { world.run_speed() } else { world.walk_speed() };
    let held = world.animation();
    if held == animation::STRAFE_LEFT || held == animation::STRAFE_RIGHT {
        speed = STRAFE_RATE;
    }
    speed = r(w(speed) * w(world.factor()));
    let mut target: Vec3 = [point[0], point[1], 0.0];
    target[2] = height(world, target)?;
    let here = world.position();
    let off = sub(target, here);
    let unit = normalize(off);
    let distance = r(elapsed as f64 * w(speed) / MICRO);
    let reach = r(w(distance) * w(distance));
    let (x, y, z) = (w(off[0]), w(off[1]), w(off[2]));
    let left = r(z * z + (y * y + x * x));
    // `fcompp; test ah, 0x41; jp`: at the point unless farther (or unordered).
    let mut to = if left <= reach {
        answer = COMPLETE;
        target
    } else {
        let s: Vec3 = std::array::from_fn(|i| r(w(distance) * w(unit[i])));
        std::array::from_fn(|i| r(w(here[i]) + w(s[i])))
    };
    let me = own_walker(world);
    let test = CreatureTest { unordered_passes: true, passes_over: false, overlap_passes: false };
    if no_creatures_on_line(world.objects(), here, to, &me, test)?.blocker.is_some() {
        return Ok(FAILED);
    }
    world.close_gui_panels();
    world.update_subareas(here, to);
    let from = world.position();
    let door = world.door_crossed(from, to)?;
    if door != INVALID
        && let Some((linked, open)) = world.door(door)
        && linked
        && open != 0
    {
        let id = world.id();
        world.post_clicked(id, door);
        return Ok(FAILED);
    }
    to[2] = height(world, to)?;
    world.set_position(to);
    Ok(answer)
}

pub fn door_crossed(statics: &impl Statics, from: Vec3, to: Vec3, door: impl Fn(u32) -> Option<(Vec3, Vec3)>) -> u32 {
    let a: Vec3 = [from[0], from[1], r(w(from[2]) + DOOR_LIFT)];
    let b: Vec3 = [to[0], to[1], r(w(to[2]) + DOOR_LIFT)];
    for index in 0..statics.box_count() {
        let bx = statics.static_box(index);
        if !box_intersect(a, b, bx.min, bx.max) {
            continue;
        }
        let Some((position, facing)) = door(bx.id) else { continue };
        let side = |p: Vec3| dot(facing, sub(p, position)) > 0.0;
        if side(a) != side(b) {
            return bx.id;
        }
    }
    INVALID
}

#[cfg(test)]
mod tests;
