//! The float steps keep the engine's: each is a rounding to f32 (`r`), the vector
//! helpers are `geometry`'s, and the inline quaternion
//! rotation every mode repeats is `move_to_point::rotate` (the nine products stored, each row summed
//! `z + (y + x)`).

use crate::Vec3;
use crate::collision::WalkHitInfo;
use crate::geometry::{add, dot, dot_inline, length, normalize, r, scale, sqrt_f, sub, w};
use crate::mesh::{Bad, Checked};
use crate::move_to_point::{MoveAction, rotate};
use crate::pathfind::field;
use crate::walk::{INVALID, walk_field, z_rotation};

pub const WALKING: u32 = 1;
pub const DONE: u32 = 2;

/// The party entry's words the modes read and write (offsets from the entry; `follow::entry` has
/// the walk's own).
pub mod entry {
    pub use crate::follow::entry::{AT, AT_STALE, F58, HEADING, KIND, POINT, STEPS};
    /// How far back along the trail the follower keeps (GetPointBackFromStart's distance, mode 5).
    pub const BACK: usize = 0x08;
    /// The path point the point it heads for lies on.
    pub const HEADING_PATH: usize = 0x24;
    /// The path point the follow point lies on.
    pub const POINT_PATH: usize = 0x34;
    /// The formation offset, turned by a path point's angle.
    pub const OFFSET: usize = 0x38;
    /// Milliseconds on the trail (mode 3 adds the walk's; 3000 moves it to kind 4; mode 2
    /// clears it).
    pub const TRAIL_MS: usize = 0x6c;
    /// Set: mode 5 waits while the leader is within 7 m.
    pub const WAIT_NEAR: usize = 0x70;
    /// Where the leader stood when mode 0 started over.
    pub const LEADER_AT: usize = 0x74;
}
use entry::*;

/// The party's follow trail (CSWPartyFollowDataArray): 100 path points of 0x28 bytes, then its
/// back pointer, head and count.
pub const PATH_POINTS: i32 = 100;

/// A path point as the modes read it (CSWPartyFollowDataArray::GetPathData's entry): where the
/// leader was (+0) and the way it faced, in degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PathData {
    pub point: Vec3,
    pub angle: f32,
}

/// The action AddActionToFront's (type, value) pairs carry: 1 int, 2 float, 3 object.
pub mod param {
    pub const INT: u32 = 1;
    pub const FLOAT: u32 = 2;
    pub const OBJECT: u32 = 3;
}

/// Action 0x40 (AIActionCheckMoveToFollowRadius), which mode 0 puts ahead of its move.
pub const ACTION_CHECK_FOLLOW_RADIUS: u32 = 0x40;
/// type: the follow-leader action whose group mode 0's actions join.
pub const ACTION_FOLLOW_LEADER: u32 = 0x3d;
/// The radius the check action 0x40 is given and ComputeSafeLocation's range in mode 0
const CHECK_RADIUS: f32 = 0.5;
const SAFE_RANGE: f32 = 3.0;
/// AddMoveToPointActionToFront's group and timeout in mode 0.
const MOVE_GROUP: u16 = 0xfffe;
const MOVE_TIMEOUT: f32 = 30.0;
/// The share of the distance modes 2 and 4 walk.
const SHARE: f64 = 0.699_999_988_079_071;
/// What the direct lines take off the walker's radius.
const TENTH: f64 = 0.100_000_001_490_116_12;
/// Mode 3's look ahead along the trail.
const LOOK_AHEAD: f64 = 5.0;
/// Mode 3: on the trail this long (milliseconds), kind 4.
const TRAIL_LIMIT: u32 = 3000;
/// Mode 5: the leader within 7 m.
const NEAR_LEADER: f32 = 49.0;
/// More steps than this in one of the trail loops: the game would not come back (Rust gives up).
const LOOP_STEPS: u32 = 1_000_000;

/// What the follow modes ask of the game, in its terms. The mode's `this` is the walker, its
/// arguments the walker's party entry, the party's follow data, the distance and the index.
pub trait FollowModeWorld {
    // --- the walker's party entry (the first argument) -------------------------------------

    /// A word of the entry (offsets below 0x88), and a write.
    fn entry_word(&mut self, offset: usize) -> Checked<u32>;
    fn set_entry_word(&mut self, offset: usize, value: u32);

    // --- the follow data (the second argument) and the client's party ----------------------

    /// CSWPartyFollowDataArray::GetPathData(index): Err outside 0..=99 (the game formats an error
    /// and reads past the array).
    fn path_data(&mut self, index: i32) -> Checked<PathData>;
    /// : the head (where the next point goes).
    fn follow_head(&mut self) -> Checked<i32>;
    /// : how many points the trail holds.
    fn follow_count(&mut self) -> Checked<i32>;
    /// on the follow data (a float in return value): where `distance` along the trail from `heading` takes
    /// the follower, stopping at `point`: (the distance left, the place, its path point).
    fn advance_on_trail(&mut self, distance: f32, index: u32, heading: Vec3, heading_path: i32, point: Vec3, point_path: i32) -> Checked<(f32, Vec3, i32)>;
    /// GetPointBackFromStart(distance, &point, &path, 0) on the follow data: the point and its
    /// path point, None where it answers 0.
    fn point_back_from_start(&mut self, distance: f32) -> Checked<Option<(Vec3, i32)>>;
    /// CSWParty::RecaulateFollowPoint on the client's party (it may rewrite this entry's follow
    /// point and path).
    fn recalculate_follow_point(&mut self);
    /// (1 statically): set, a rotation of w = 1 or -1 is taken as none.
    fn shortcut(&mut self) -> bool;
    /// CClientExoAppInternal::ServerToClientObjectId.
    fn server_to_client(&mut self, id: u32) -> u32;
    /// CSWParty::IsPartyMember(client id) on the client's party.
    fn is_party_member(&mut self, client_id: u32) -> Checked<bool>;
    /// CSWParty::GetCharacter(0)'s (the leader's client creature, read unchecked: Err for
    /// none).
    fn leader_client_position(&mut self) -> Checked<Vec3>;
    /// ClientToServerObjectId of the client party's first slot, then
    /// GetCreatureByGameObjectID: its, None for no creature.
    fn leader_server_position(&mut self) -> Checked<Option<Vec3>>;

    // --- the walker (this) ---------------------------------------------------------------------

    fn walker_id(&mut self) -> u32;
    fn walker_area(&mut self) -> u32;
    fn walker_position(&mut self) -> Vec3;
    fn walk_elapsed(&mut self) -> u32;
    /// (whether it takes commands), and a write.
    fn commandable(&mut self) -> u32;
    fn set_commandable(&mut self, value: u32);
    /// (the movement state) written.
    fn set_walker_state(&mut self, state: u32);
    /// A word of its CPathfindInformation, and a write.
    fn request_word(&mut self, offset: usize) -> u32;
    fn set_request_word(&mut self, offset: usize, value: u32);

    // --- its area (CSWSObject::GetArea) -------------------------------------------------------

    /// GetArea isn't 0.
    fn in_area(&mut self) -> bool;
    /// GetArea's (its object id).
    fn area_id(&mut self) -> Checked<u32>;
    /// CSWSArea::ComputeHeight(point, 1, 0, 0), stored as a float.
    fn compute_height(&mut self, point: Vec3) -> Checked<f32>;
    /// CSWSArea::TestDirectLine(from, to, &radius, height, 0, hit): its code (1 clear, -3 a
    /// creature in the way); `hit` the CWalkHitInfo it fills (None: 0 passed).
    fn test_direct_line(&mut self, from: Vec3, to: Vec3, radius: f32, height: f32, hit: Option<&mut WalkHitInfo>) -> Checked<i32>;
    /// CSWSArea::TestSafeLocationPoint(point, the walker's request).
    fn safe_point(&mut self, point: Vec3) -> Checked<bool>;
    /// CSWSArea::ComputeSafeLocation(&point, range, the walker's request, 0, &point): the point as
    /// it leaves it (its answer is dropped).
    fn compute_safe_location(&mut self, point: Vec3, range: f32) -> Checked<Vec3>;

    // --- what the modes queue -----------------------------------------------------------------

    /// on the walker: the group of the first action of that type in its
    /// queue, None for none.
    fn action_group(&mut self, kind: u32) -> Checked<Option<u16>>;
    /// CSWSObject::AddActionToFront(kind, group, (type, value) pairs...) on the walker.
    fn add_action_to_front(&mut self, kind: u32, group: u16, params: &[(u32, u32)]);
    /// CSWSCreature::AddMoveToPointActionToFront on the walker.
    fn add_move_to_front(&mut self, action: &MoveAction);
    /// AddEventDeltaTime(0, 0, object, walker, 10, a CScriptEvent of type 0x1f): what blocked the
    /// walk tells the walker.
    fn post_blocked(&mut self, object: u32, walker: u32);
}

fn entry_f<W: FollowModeWorld + ?Sized>(world: &mut W, offset: usize) -> Checked<f32> {
    Ok(f32::from_bits(world.entry_word(offset)?))
}

fn entry_i<W: FollowModeWorld + ?Sized>(world: &mut W, offset: usize) -> Checked<i32> {
    Ok(world.entry_word(offset)? as i32)
}

fn entry_v<W: FollowModeWorld + ?Sized>(world: &mut W, offset: usize) -> Checked<Vec3> {
    Ok([entry_f(world, offset)?, entry_f(world, offset + 4)?, entry_f(world, offset + 8)?])
}

fn set_entry_v<W: FollowModeWorld + ?Sized>(world: &mut W, offset: usize, v: Vec3) {
    for (k, c) in v.into_iter().enumerate() {
        world.set_entry_word(offset + 4 * k, c.to_bits());
    }
}

fn request_f<W: FollowModeWorld + ?Sized>(world: &mut W, offset: usize) -> f32 {
    f32::from_bits(world.request_word(offset))
}

/// The walker's radius less a tenth (`fld; fstp; fld; fsub qword 0.1; fstp`), as the blocked
/// tests take it.
fn narrow_radius<W: FollowModeWorld + ?Sized>(world: &mut W) -> f32 {
    r(w(request_f(world, field::RADIUS)) - TENTH)
}

/// The path index after `i` (`inc; cmp 0x64; jl`): 100 wraps to 0, a negative index counts up.
fn next_path(i: i32) -> i32 {
    let n = i.wrapping_add(1);
    if n < PATH_POINTS { n } else { 0 }
}

/// The entry's formation offset turned by a path point's angle, as each mode repeats it inline:
/// DegToRad, Quaternion((0, 0, 1), radians), the offset itself when the shortcut takes w = 1 or -1
/// as no rotation (`fcomp 1.0; test ah, 0x44; jnp` and `fcomp -1.0; jp`), else the rotation.
fn turned<W: FollowModeWorld + ?Sized>(world: &mut W, degrees: f32, offset: Vec3) -> Vec3 {
    let q = z_rotation(degrees);
    if world.shortcut() && (q[0] == 1.0 || q[0] == -1.0) { offset } else { rotate(q, offset) }
}

/// The two halves of `v` each component `fld a; fadd b` stored: `a + b`.
fn sum(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|k| r(w(a[k]) + w(b[k])))
}

/// `fld b; fsubr a` stored, each component: `a - b` (the same as `sub`, written where the code
/// has it inline).
fn less(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|k| r(w(a[k]) - w(b[k])))
}

/// The mode the entry's kind names (0 to 10), its answer; `distance` is what it leaves of the
/// walk's distance. Err for another kind or where the game would read
/// past what it has (a path index outside the trail, no leader, no area).
pub fn follow_mode<W: FollowModeWorld + ?Sized>(world: &mut W, kind: u32, distance: &mut f32, index: u32) -> Checked<u32> {
    match kind {
        0 => start_over(world),
        1 => along_trail(world, distance, index),
        2 => toward_heading(world, distance),
        3 => on_trail(world, distance, index),
        4 => toward_formation(world, distance),
        5 => back_from_start(world),
        6 => wait_for_point(world, 1),
        7 => wait_for_point(world, 3),
        8 => wait_for_point(world, 4),
        9 => wait_for_point(world, 2),
        10 => skip_to_safe(world, distance),
        _ => Err(Bad),
    }
}

/// The functions by kind.
pub const MODES: [u32; 11] = [0x005c_7370, 0x005c_7ad0, 0x005c_87e0, 0x005c_8c20, 0x005c_a000, 0x005c_a6a0, 0x005c_acd0, 0x005c_ae00, 0x005c_af30, 0x005c_b060, 0x005c_b190];

// --- kind 0: ------------------------------------------------------------------------

fn start_over<W: FollowModeWorld + ?Sized>(world: &mut W) -> Checked<u32> {
    world.recalculate_follow_point();
    let point = entry_v(world, POINT)?;
    let path = entry_i(world, POINT_PATH)?;
    let degrees = world.path_data(path)?.angle;
    let offset = entry_v(world, OFFSET)?;
    let turn = turned(world, degrees, offset);
    // operator*(spot, &point, turned): `turned + point`.
    let mut spot = add(point, turn);
    spot[2] = world.compute_height(spot)?;
    set_entry_v(world, HEADING, point);
    world.set_entry_word(HEADING_PATH, path as u32);
    world.set_request_word(walk_field::AVOIDED, INVALID);
    for k in 0..3 {
        world.set_request_word(walk_field::AVOIDED_AT + 4 * k, 0);
    }
    let area = world.area_id()?;
    let commandable = world.commandable();
    world.set_commandable(1);
    let group = world.action_group(ACTION_FOLLOW_LEADER)?.unwrap_or(0xffff);
    let (goal, kind) = if world.safe_point(spot)? { (spot, 6) } else { (world.compute_safe_location(point, SAFE_RANGE)?, 7) };
    world.add_action_to_front(
        ACTION_CHECK_FOLLOW_RADIUS,
        group,
        &[
            (param::FLOAT, goal[0].to_bits()),
            (param::FLOAT, goal[1].to_bits()),
            (param::FLOAT, goal[2].to_bits()),
            (param::OBJECT, area),
            (param::OBJECT, INVALID),
            (param::INT, 1),
            (param::FLOAT, CHECK_RADIUS.to_bits()),
        ],
    );
    let walker_area = world.walker_area();
    world.add_move_to_front(&MoveAction {
        group: MOVE_GROUP,
        goal,
        area: walker_area,
        target: INVALID,
        run: 1,
        range: 0.0,
        timeout: MOVE_TIMEOUT,
        client_path: 0,
        client_id: 0,
        formation: 0,
        bits_7: 0,
        shorten: 0,
        bit_9: 0,
        offset: [0.0; 3],
        deadline: (0, 0),
        bit_10: 0,
    });
    world.set_entry_word(KIND, kind);
    world.set_walker_state(u32::MAX);
    world.set_commandable(commandable);
    if let Some(at) = world.leader_server_position()? {
        set_entry_v(world, LEADER_AT, at);
    }
    world.set_entry_word(AT_STALE, 1);
    Ok(DONE)
}

// --- kind 1: ------------------------------------------------------------------------

fn along_trail<W: FollowModeWorld + ?Sized>(world: &mut W, distance: &mut f32, index: u32) -> Checked<u32> {
    let mut hit = WalkHitInfo::new();
    let point_path = entry_i(world, POINT_PATH)?;
    let heading_path = entry_i(world, HEADING_PATH)?;
    let heading = entry_v(world, HEADING)?;
    let point = entry_v(world, POINT)?;
    let (_left, out, out_path) = world.advance_on_trail(*distance, index, heading, heading_path, point, point_path)?;
    let radius = request_f(world, field::RADIUS);
    let height = request_f(world, field::HEIGHT);
    let heading = entry_v(world, HEADING)?;
    world.test_direct_line(heading, out, radius, height, Some(&mut hit))?;
    let before = match out_path.wrapping_sub(1) {
        b if b < 0 => b.wrapping_add(PATH_POINTS),
        b => b,
    };
    let angle_at = world.path_data(out_path)?.angle;
    let angle_before = world.path_data(before)?.angle;
    let offset = entry_v(world, OFFSET)?;
    let at_point = world.path_data(out_path)?.point;
    let before_point = world.path_data(before)?.point;
    let turn = turned(world, angle_at, offset);
    let spot_at = add(at_point, turn);
    let turn = turned(world, angle_before, offset);
    let spot_before = add(before_point, turn);
    let reached = length(sub(out, before_point));
    let span = length(sub(at_point, before_point));
    let share = r(w(reached) / w(span));
    // Vector::operator-= (the spots' difference), each component `fmul share` stored, then
    // operator* (`v + spot_before`).
    let v = sub(spot_at, spot_before).map(|c| r(w(c) * w(share)));
    let mut spot = add(spot_before, v);
    if world.in_area() {
        spot[2] = world.compute_height(spot)?;
    }
    let points = sub(before_point, at_point);
    let points = dot(points, points);
    let spots = sub(spot_before, spot_at);
    let spots = dot(spots, spots);
    world.set_entry_word(F58, r(w(spots) / w(points)).to_bits());
    let radius = request_f(world, field::RADIUS);
    let height = request_f(world, field::HEIGHT);
    let at = entry_v(world, AT)?;
    if world.test_direct_line(at, spot, radius, height, Some(&mut hit))? != 1 {
        world.set_entry_word(KIND, 2);
        return Ok(WALKING);
    }
    let radius = request_f(world, field::RADIUS);
    let height = request_f(world, field::HEIGHT);
    let mut code = world.test_direct_line(spot, out, radius, height, Some(&mut hit))?;
    let client = world.server_to_client(hit.object);
    if code == -3 && world.is_party_member(client)? {
        code = 1;
    }
    if code != 1 {
        world.set_entry_word(KIND, 2);
        return Ok(WALKING);
    }
    set_entry_v(world, AT, spot);
    world.set_entry_word(STEPS, 0);
    set_entry_v(world, HEADING, out);
    world.set_entry_word(HEADING_PATH, out_path as u32);
    Ok(DONE)
}

// --- kind 2: ------------------------------------------------------------------------

/// What a blocked test leaves the follower: a party member in the way (the client's party, by the
/// hit report's object) passes.
fn party_member_in_way<W: FollowModeWorld + ?Sized>(world: &mut W, hit: &WalkHitInfo) -> Checked<bool> {
    let client = world.server_to_client(hit.object);
    world.is_party_member(client)
}

fn toward_heading<W: FollowModeWorld + ?Sized>(world: &mut W, distance: &mut f32) -> Checked<u32> {
    let mut reach = r(w(*distance) * SHARE);
    let heading = entry_v(world, HEADING)?;
    let at = entry_v(world, AT)?;
    let way = sub(heading, at);
    let along = normalize(way);
    let square = dot_inline(way, way);
    let mut kind = world.entry_word(KIND)?;
    // `fld square; fld reach; fmul reach; fstp; fld; fcompp; test ah, 1; jne`: beyond reach when
    // the reach's square is below (or unordered).
    let (there, answer) = if r(w(reach) * w(reach)) >= square {
        let way_length = sqrt_f(square);
        *distance = r(w(*distance) - w(way_length) / SHARE);
        reach = r(w(reach) - w(way_length));
        kind = 3;
        (heading, WALKING)
    } else {
        let step = along.map(|c| r(w(reach) * w(c)));
        let at = entry_v(world, AT)?;
        *distance = 0.0;
        reach = 0.0;
        (sum(step, at), DONE)
    };
    let _ = reach;
    let mut hit = WalkHitInfo::new();
    let radius = narrow_radius(world);
    let height = request_f(world, field::HEIGHT);
    let at = entry_v(world, AT)?;
    let code = world.test_direct_line(at, there, radius, height, Some(&mut hit))?;
    let member = if code == -3 { party_member_in_way(world, &hit)? } else { false };
    if code == 1 {
        world.set_entry_word(TRAIL_MS, 0);
        set_entry_v(world, AT, there);
        world.set_entry_word(KIND, kind);
        return Ok(answer);
    }
    if code == -3 && !member {
        world.set_entry_word(KIND, 10);
        return Ok(DONE);
    }
    let walker = world.walker_id();
    world.post_blocked(hit.object, walker);
    Ok(DONE)
}

// --- kind 3: ------------------------------------------------------------------------

/// (kind 3): on the trail.
///
/// Done in every case.
fn on_trail<W: FollowModeWorld + ?Sized>(world: &mut W, distance: &mut f32, index: u32) -> Checked<u32> {
    let point_path = entry_i(world, POINT_PATH)?;
    let heading_path = entry_i(world, HEADING_PATH)?;
    let heading = entry_v(world, HEADING)?;
    let point = entry_v(world, POINT)?;
    let (left, mut out, mut out_path) = world.advance_on_trail(*distance, index, heading, heading_path, point, point_path)?;
    let elapsed = world.walk_elapsed();
    let ms = world.entry_word(TRAIL_MS)?.wrapping_add(elapsed);
    world.set_entry_word(TRAIL_MS, ms);
    let mut hit = WalkHitInfo::new();
    let radius = narrow_radius(world);
    let height = request_f(world, field::HEIGHT);
    let heading = entry_v(world, HEADING)?;
    let mut code = world.test_direct_line(heading, out, radius, height, Some(&mut hit))?;
    let mut member = if code == -3 { party_member_in_way(world, &hit)? } else { false };
    if code == -3 && !member {
        (out, out_path) = trail_blocked(world, out, out_path)?;
        let radius = narrow_radius(world);
        let height = request_f(world, field::HEIGHT);
        let heading = entry_v(world, HEADING)?;
        code = world.test_direct_line(heading, out, radius, height, Some(&mut hit))?;
        if code == -3 {
            member = party_member_in_way(world, &hit)?;
        }
    }
    if code == 1 {
        trail_clear(world, distance, left, out, out_path)?;
        return Ok(DONE);
    }
    if code == -3 {
        if !member {
            world.set_entry_word(KIND, 10);
        }
        return Ok(DONE);
    }
    *distance = 0.0;
    let walker = world.walker_id();
    world.post_blocked(hit.object, walker);
    Ok(DONE)
}

/// fall back after a blocked line: unless the walk reached the path point the entry
/// heads for, that point instead; when the walker stands exactly on it (operator==, x, y and
/// z equal as floats) and the next index is at most the one the walk reached, the next one (100
/// wraps to 0).
fn trail_blocked<W: FollowModeWorld + ?Sized>(world: &mut W, out: Vec3, out_path: i32) -> Checked<(Vec3, i32)> {
    let heading_path = entry_i(world, HEADING_PATH)?;
    if heading_path == out_path {
        return Ok((out, out_path));
    }
    let reached = out_path;
    let mut path = heading_path;
    let mut place = world.path_data(path)?.point;
    let here = world.walker_position();
    if place == here && path.wrapping_add(1) <= reached {
        path = next_path(path);
        place = world.path_data(path)?.point;
    }
    Ok((place, path))
}

/// with a clear line to the place: the entry takes it, then the formation spot there
/// and the look ahead.
fn trail_clear<W: FollowModeWorld + ?Sized>(world: &mut W, distance: &mut f32, left: f32, out: Vec3, out_path: i32) -> Checked<()> {
    set_entry_v(world, HEADING, out);
    world.set_entry_word(HEADING_PATH, out_path as u32);
    set_entry_v(world, AT, out);
    world.set_entry_word(STEPS, 0);
    *distance = left;
    let angle = world.path_data(out_path)?.angle;
    let offset = entry_v(world, OFFSET)?;
    let turn = turned(world, angle, offset);
    let spot = add(out, turn);
    let mut hit = WalkHitInfo::new();
    let radius = request_f(world, field::RADIUS);
    let height = request_f(world, field::HEIGHT);
    if world.test_direct_line(out, spot, radius, height, Some(&mut hit))? != 1 {
        return Ok(());
    }
    if look_ahead(world, spot)? && world.entry_word(TRAIL_MS)? >= TRAIL_LIMIT {
        world.set_entry_word(KIND, 4);
        *distance = 0.0;
    }
    Ok(())
}

/// look ahead from the formation spot `start`: true when it ran its 5 m (or reached
/// the follow point's spot) with every line clear and no spot repeated.
///
/// While under or at 5 m walked (`fcomp 5.0; test ah, 0x41; jp`: NaN stops) and not done: the path
/// point i gives the next spot: on the follow point's path point the follow
/// point's spot, and the look's end is 5 m from the spot it had reached in that direction
/// (normalize, `5 - walked` times each component, plus the place), done; otherwise the path point's
/// own spot. The same place as the last (operator==) ends the look, failed. Else TestDirectLine(the
/// last, the next, full radius, no report): blocked ends it failed; the way (each component `fsubr`)
/// is added to the walk (vector_magnitude `fadd` stored), and on to the next index (100 wraps to 0).
fn look_ahead<W: FollowModeWorld + ?Sized>(world: &mut W, start: Vec3) -> Checked<bool> {
    let mut done = false;
    let mut clear = true;
    let mut walked = 0.0f32;
    let mut i = entry_i(world, HEADING_PATH)?;
    let mut last = start;
    let mut steps = 0u32;
    while !done && walked <= 5.0 {
        steps += 1;
        if steps > LOOP_STEPS {
            return Err(Bad);
        }
        let angle = world.path_data(i)?.angle;
        let next = if i == entry_i(world, POINT_PATH)? {
            let offset = entry_v(world, OFFSET)?;
            let turn = turned(world, angle, offset);
            let point = entry_v(world, POINT)?;
            let spot = sum(turn, point);
            let way = less(spot, last);
            let rest = r(LOOK_AHEAD - w(walked));
            let toward = normalize(way).map(|c| r(w(rest) * w(c)));
            done = true;
            sum(toward, last)
        } else {
            let offset = entry_v(world, OFFSET)?;
            let turn = turned(world, angle, offset);
            let point = world.path_data(i)?.point;
            sum(turn, point)
        };
        if last == next {
            return Ok(false);
        }
        let radius = request_f(world, field::RADIUS);
        let height = request_f(world, field::HEIGHT);
        if world.test_direct_line(last, next, radius, height, None)? != 1 {
            done = true;
            clear = false;
        }
        let step = less(next, last);
        walked = r(w(length(step)) + w(walked));
        last = next;
        i = next_path(i);
    }
    Ok(clear)
}

// --- kind 4: ------------------------------------------------------------------------

fn toward_formation<W: FollowModeWorld + ?Sized>(world: &mut W, distance: &mut f32) -> Checked<u32> {
    let mut hit = WalkHitInfo::new();
    let mut reach = r(w(*distance) * SHARE);
    let path = entry_i(world, HEADING_PATH)?;
    let angle = world.path_data(path)?.angle;
    let offset = entry_v(world, OFFSET)?;
    let turn = turned(world, angle, offset);
    let heading = entry_v(world, HEADING)?;
    let spot = add(heading, turn);
    let at = entry_v(world, AT)?;
    let way = sub(spot, at);
    let square = dot(way, way);
    let mut kind = world.entry_word(KIND)?;
    // `fld square; fld reach; fmul reach; fstp; fld; fcompp; test ah, 1; jne`.
    let (there, answer) = if r(w(reach) * w(reach)) >= square {
        let way_length = sqrt_f(square);
        *distance = r(w(*distance) - w(way_length) / SHARE);
        reach = r(w(reach) - w(way_length));
        kind = 1;
        (spot, WALKING)
    } else {
        let step = scale(normalize(way), reach);
        let at = entry_v(world, AT)?;
        *distance = 0.0;
        reach = 0.0;
        (add(at, step), DONE)
    };
    let _ = reach;
    let radius = narrow_radius(world);
    let height = request_f(world, field::HEIGHT);
    let at = entry_v(world, AT)?;
    if world.test_direct_line(at, there, radius, height, Some(&mut hit))? == 1 {
        set_entry_v(world, AT, there);
        world.set_entry_word(KIND, kind);
        return Ok(answer);
    }
    let radius = narrow_radius(world);
    let height = request_f(world, field::HEIGHT);
    let at = entry_v(world, AT)?;
    let heading = entry_v(world, HEADING)?;
    let code = world.test_direct_line(at, heading, radius, height, Some(&mut hit))?;
    let member = if code == -3 { party_member_in_way(world, &hit)? } else { false };
    if code == 1 {
        world.set_entry_word(KIND, 2);
        return Ok(WALKING);
    }
    if !member {
        world.set_entry_word(KIND, 10);
    }
    Ok(DONE)
}

// --- kind 5: ------------------------------------------------------------------------

fn back_from_start<W: FollowModeWorld + ?Sized>(world: &mut W) -> Checked<u32> {
    if world.follow_count()? < 5 {
        return Ok(DONE);
    }
    let back = entry_f(world, BACK)?;
    let Some((point, path)) = world.point_back_from_start(back)? else {
        return Ok(DONE);
    };
    set_entry_v(world, HEADING, point);
    world.set_entry_word(HEADING_PATH, path as u32);
    set_entry_v(world, POINT, point);
    world.set_entry_word(POINT_PATH, path as u32);
    let leader = world.leader_client_position()?;
    let here = world.walker_position();
    let off = sub(leader, here);
    if world.entry_word(WAIT_NEAR)? != 0 && dot(off, off) < NEAR_LEADER {
        return Ok(DONE);
    }
    world.set_entry_word(WAIT_NEAR, 0);
    let mut hit = WalkHitInfo::new();
    let path = entry_i(world, HEADING_PATH)?;
    let angle = world.path_data(path)?.angle;
    let offset = entry_v(world, OFFSET)?;
    let turn = turned(world, angle, offset);
    let heading = entry_v(world, HEADING)?;
    let spot = add(heading, turn);
    let radius = narrow_radius(world);
    let height = request_f(world, field::HEIGHT);
    let at = entry_v(world, AT)?;
    if world.test_direct_line(at, spot, radius, height, Some(&mut hit))? == 1 {
        world.set_entry_word(KIND, 4);
        return Ok(DONE);
    }
    let radius = narrow_radius(world);
    let height = request_f(world, field::HEIGHT);
    let at = entry_v(world, AT)?;
    let heading = entry_v(world, HEADING)?;
    if world.test_direct_line(at, heading, radius, height, Some(&mut hit))? == 1 {
        world.set_entry_word(KIND, 2);
        return Ok(DONE);
    }
    world.set_entry_word(KIND, 0);
    Ok(WALKING)
}


fn wait_for_point<W: FollowModeWorld + ?Sized>(world: &mut W, then: u32) -> Checked<u32> {
    let heading_path = entry_i(world, HEADING_PATH)?;
    let point_path = entry_i(world, POINT_PATH)?;
    let head = world.follow_head()?;
    if first_reached(heading_path, &[head, point_path])? == 0 {
        return Ok(DONE);
    }
    if point_path == heading_path {
        let at = world.path_data(heading_path)?.point;
        let to_heading = sub(at, entry_v(world, HEADING)?);
        let to_point = sub(at, entry_v(world, POINT)?);
        // dotProd stored as a float, the first kept as a double (`fstp qword`): the same value.
        if dot(to_point, to_point) < dot(to_heading, to_heading) {
            world.set_entry_word(KIND, then);
            return Ok(WALKING);
        }
        return Ok(DONE);
    }
    world.set_entry_word(KIND, then);
    Ok(WALKING)
}

/// Which of `targets` the walk from `from` along the trail (`next_path`) meets first, testing them
/// in order at each index: its position in `targets`. A negative start counts up to 0 first (the
/// game spends up to 2^31 steps there; this skips the ones no target is on). Err where the walk
/// would never meet one (the game loops for good).
fn first_reached(from: i32, targets: &[i32]) -> Checked<usize> {
    let mut i = from;
    if i < 0 {
        // The first target in [i, -1], else 0.
        match targets.iter().filter(|&&t| t >= i && t < 0).min() {
            Some(&t) => i = t,
            None => i = 0,
        }
    }
    for _ in 0..=PATH_POINTS {
        if let Some(k) = targets.iter().position(|&t| t == i) {
            return Ok(k);
        }
        i = next_path(i);
    }
    Err(Bad)
}

// --- kind 10: -----------------------------------------------------------------------

fn skip_to_safe<W: FollowModeWorld + ?Sized>(world: &mut W, distance: &mut f32) -> Checked<u32> {
    let point_path = entry_i(world, POINT_PATH)?;
    let mut i = entry_i(world, HEADING_PATH)?;
    let head = world.follow_head()?;
    let follow_point = world.path_data(point_path)?.point;
    let mut place = world.path_data(i)?.point;
    let _ = dot(sub(follow_point, place), sub(follow_point, place));
    i = next_path(i);
    place = world.path_data(i)?.point;
    let mut steps = 0u32;
    while !world.safe_point(place)? && i != head {
        steps += 1;
        if steps > LOOP_STEPS {
            return Err(Bad);
        }
        i = next_path(i);
        place = world.path_data(i)?.point;
    }
    if i != head {
        world.set_entry_word(HEADING_PATH, i as u32);
        set_entry_v(world, HEADING, place);
        set_entry_v(world, AT, place);
        *distance = 0.0;
        world.set_entry_word(KIND, 2);
    }
    Ok(DONE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trail_wraps_at_100_and_counts_up_from_below_0() {
        assert_eq!(next_path(0), 1);
        assert_eq!(next_path(98), 99);
        assert_eq!(next_path(99), 0);
        assert_eq!(next_path(150), 0);
        assert_eq!(next_path(-5), -4);
        assert_eq!(next_path(-1), 0);
        assert_eq!(next_path(i32::MAX), i32::MIN);
    }

    #[test]
    fn the_twins_meet_the_head_or_the_point_in_trail_order() {
        // From 10: the point at 12 before the head at 40.
        assert_eq!(first_reached(10, &[40, 12]), Ok(1));
        // The head first.
        assert_eq!(first_reached(10, &[11, 12]), Ok(0));
        // Both at the start: the head is tested first.
        assert_eq!(first_reached(10, &[10, 10]), Ok(0));
        // Round the end: 95 .. 99, 0 .. 3.
        assert_eq!(first_reached(95, &[50, 3]), Ok(1));
        // Below 0: counting up through -3 meets the point there.
        assert_eq!(first_reached(-10, &[5, -3]), Ok(1));
        assert_eq!(first_reached(i32::MIN, &[5, 7]), Ok(0));
        // Neither on the trail: the game loops for good.
        assert_eq!(first_reached(10, &[200, -7]), Err(Bad));
    }
}
