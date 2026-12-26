//! The array lives inside the client party: its functions take the party's
//! [`ClientPartyEnv`] and read and write the trail at [`FOLLOW`] + its offsets. Its is a
//! pointer back to the party; the constructor sets it to the party itself and nothing else
//! writes it, so "the party" here is always the env's.
//!
//! The floats follow the x87 code the compiler wrote: each operation rounds to double (the CRT's
//! control word), a value is rounded to float where the code stores it, and a float copied
//! through the FPU comes out with a signaling NaN made quiet
//! ([`quiet`]); a float copied with `mov` keeps its bits.

// The branches mirror the x87 tests (`fcomp` + `test ah,..`), NaN included: `!(a < b)` is not `a >= b`.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::client_party::{self as party, ClientPartyEnv, layout};
use crate::position::{RAD_TO_DEG, add as vec_add, deg_to_rad, rotate, yaw as heading, z_quaternion};
use crate::{Answer, INVALID, Left, Vec3};

pub use crate::client_party::layout::FOLLOW;

/// The follow data's fields (offsets from [`FOLLOW`]).
pub mod at {
    /// A trail point (0x28 bytes): the position (+0), the heading in degrees, the
    /// corrected point for follower 1 and follower 2 ProcessPoint writes.
    pub const POINT_SIZE: usize = 0x28;
    pub const POINTS: i32 = 100;
    pub const YAW: usize = 0x0c;
    pub const FOLLOWER_1: usize = 0x10;
    pub const FOLLOWER_2: usize = 0x1c;
    /// The pointer back to the party (the party itself).
    pub const PARTY: usize = 0xfa0;
    /// The write cursor (the next point written) and how many points are filled (100 at most).
    pub const HEAD: usize = 0xfa4;
    pub const FILLED: usize = 0xfa8;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Statics {
    /// : the yaw of the last point taken (a float's bits).
    pub last_yaw: u32,
    /// : the last point taken (floats' bits).
    pub last_point: [u32; 3],
    /// : bit 0 set once the last point has been zeroed (the function-static guard).
    pub once: u32,
    /// : SmoothFollowPath's counter (+6 a smoothing, back to 0 past 40; nothing reads it).
    pub smooth_count: u32,
}

/// The statics' addresses, for the implementations that read them from the game.
pub const STATIC_LAST_YAW: usize = 0x00a7_fe80;
pub const STATIC_LAST_POINT: usize = 0x00a7_fe84;
pub const STATIC_ONCE: usize = 0x00a7_fe90;
pub const STATIC_SMOOTH: usize = 0x00a7_fe94;

/// The double constants the code compares and scales with.
const QUARTER: f64 = 0.25;
const FAR: f64 = 49.0;
const PACE_FAST: f64 = 100.0;
const NEAR_ZERO: f64 = 1e-05;
const ONE: f64 = 1.0;
/// SmoothFollowPath's buffer: 201 points (0xc9), 200 filled by the loop at most.
const BUFFER: usize = 201;
/// More rounds than this in SmoothFollowPath's loop: the game would never come back (Rust declines).
const LOOP_CAP: u32 = 100_000;

// --- the game's float steps ------------------------------------------------------------------

/// `fstp dword`: a value on the FPU stored as a float.
#[inline]
pub fn r(x: f64) -> f32 {
    x as f32
}

#[inline]
pub fn w(x: f32) -> f64 {
    x as f64
}

/// A float's bits after `fld dword` + `fstp dword`: a signaling NaN comes out quiet (bit 22 set),
/// everything else as it was.
pub fn quiet_bits(bits: u32) -> u32 {
    if bits & 0x7f80_0000 == 0x7f80_0000 && bits & 0x007f_ffff != 0 { bits | 0x0040_0000 } else { bits }
}

pub fn quiet(x: f32) -> f32 {
    f32::from_bits(quiet_bits(x.to_bits()))
}

/// `fld dword` + `fchs` + `fstp dword`: the sign flipped (a signaling NaN made quiet first).
pub fn negate(x: f32) -> f32 {
    f32::from_bits(quiet_bits(x.to_bits()) ^ 0x8000_0000)
}

/// Vector::operator-=, which despite its name returns `a - b`.
pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [0, 1, 2].map(|i| r(w(a[i]) - w(b[i])))
}

/// operator*, which despite its name returns `a + b` (as `b + a`): the same as
/// position.rs's `add`.
pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    vec_add(a, b)
}

/// vectorComponentMult: `s * v`, each product stored.
pub fn scale(v: Vec3, s: f32) -> Vec3 {
    v.map(|c| r(w(s) * w(c)))
}

/// dotProd: `(a.x b.x + a.y b.y) + a.z b.z`, stored as a float. The inline sums some
/// functions write (`z z + (y y + x x)`) are the same value.
pub fn dot(a: Vec3, b: Vec3) -> f32 {
    r(w(a[0]) * w(b[0]) + w(a[1]) * w(b[1]) + w(a[2]) * w(b[2]))
}

/// The CRT's sqrt of a float widened to double, the result stored as a float.
pub fn sqrt_f(x: f32) -> f32 {
    r(w(x).sqrt())
}

/// vector_magnitude: the sum of squares stored as a float, then its square root.
pub fn length(v: Vec3) -> f32 {
    sqrt_f(r(w(v[2]) * w(v[2]) + (w(v[1]) * w(v[1]) + w(v[0]) * w(v[0]))))
}

/// The length normalize and Vector::Normalize take as none.
const TINY: f64 = 1e-9;

/// normalize and Vector::Normalize: `v` times `1 / length`, the inverse
/// stored as a float; (1, 0, 0) for a length below 1e-9 (a NaN length goes on and makes NaNs).
pub fn normalize(v: Vec3) -> Vec3 {
    let length = length(v);
    if w(length) < TINY {
        return [1.0, 0.0, 0.0];
    }
    scale(v, r(1.0 / w(length)))
}

pub fn z_turn(degrees: f32) -> [f32; 4] {
    z_quaternion(deg_to_rad(degrees))
}

/// The rotation the follow code applies with a quaternion it has just made (the matrix of
/// position.rs's `rotate`): with set (its static value) a w of 1 or -1 is taken as
/// no rotation; with it clear the matrix is always made.
pub fn turn(q: [f32; 4], v: Vec3, shortcut: bool) -> Vec3 {
    if shortcut {
        return rotate(q, v);
    }
    // The matrix for w = +-1 too: `rotate` returns `v` unchanged there, so make it with a w
    // nudged off the shortcut by computing the products directly.
    let [qw, x, y, z] = q;
    let p = |a: f32, b: f32| r(w(a) * w(b));
    let (xx, yy, zz) = (p(x, x), p(y, y), p(z, z));
    let (xy, xz, xw, yz, yw, zw) = (p(x, y), p(x, z), p(x, qw), p(y, z), p(y, qw), p(z, qw));
    let [ox, oy, oz] = v.map(f64::from);
    let two = 2.0;
    let rx = oz * ((w(yw) + w(xz)) * two) + (oy * ((w(xy) - w(zw)) * two) + ox * (1.0 - (w(zz) + w(yy)) * two));
    let ry = oz * ((w(yz) - w(xw)) * two) + (oy * (1.0 - (w(zz) + w(xx)) * two) + ox * ((w(zw) + w(xy)) * two));
    let rz = oz * (1.0 - (w(yy) + w(xx)) * two) + (oy * ((w(xw) + w(yz)) * two) + ox * ((w(xz) - w(yw)) * two));
    [r(rx), r(ry), r(rz)]
}

/// Yaw: `atan2(-x, y)` stored as a float, in degrees.
pub fn yaw(v: Vec3) -> f32 {
    heading(v)
}

/// Yaw's multiplier, the double 57.2957763671875.
pub const YAW_DEGREES: f64 = RAD_TO_DEG;

// --- the party's memory ------------------------------------------------------------------------

fn dword<E: ClientPartyEnv + ?Sized>(e: &E, at: usize) -> u32 {
    e.party_read(at)
}

fn int<E: ClientPartyEnv + ?Sized>(e: &E, at: usize) -> i32 {
    e.party_read(at) as i32
}

fn float<E: ClientPartyEnv + ?Sized>(e: &E, at: usize) -> f32 {
    f32::from_bits(e.party_read(at))
}

fn vec<E: ClientPartyEnv + ?Sized>(e: &E, at: usize) -> Vec3 {
    [0, 1, 2].map(|i| f32::from_bits(e.party_read(at + 4 * i)))
}

fn set_vec<E: ClientPartyEnv + ?Sized>(e: &mut E, at: usize, v: Vec3) {
    for (i, c) in v.iter().enumerate() {
        e.party_write(at + 4 * i, c.to_bits());
    }
}

fn head<E: ClientPartyEnv + ?Sized>(e: &E) -> i32 {
    int(e, FOLLOW + at::HEAD)
}

/// `index - 1`, wrapped to the end of the trail when it goes negative (`sub 1; jns`).
pub fn before(index: i32) -> i32 {
    let i = index.wrapping_sub(1);
    if i < 0 { i.wrapping_add(at::POINTS) } else { i }
}

/// The head moved on: `head < 99 ? head + 1 : 0` (signed), written.
fn advance_head<E: ClientPartyEnv + ?Sized>(e: &mut E) {
    let h = head(e);
    let next = if h < at::POINTS - 1 { h.wrapping_add(1) } else { 0 };
    e.party_write(FOLLOW + at::HEAD, next as u32);
}

pub fn path_data(index: i32) -> Answer<usize> {
    let at = FOLLOW as i64 + index as i64 * at::POINT_SIZE as i64;
    if at < 0 || at as usize + at::POINT_SIZE > layout::PARTY_SIZE {
        return Err(Left);
    }
    Ok(at as usize)
}

/// A point's position.
pub fn point<E: ClientPartyEnv + ?Sized>(e: &E, index: i32) -> Answer<Vec3> {
    Ok(vec(e, path_data(index)?))
}

/// A point's yaw.
pub fn point_yaw<E: ClientPartyEnv + ?Sized>(e: &E, index: i32) -> Answer<f32> {
    Ok(float(e, path_data(index)? + at::YAW))
}

// --- construction and reset -------------------------------------------------------------------

pub fn reset<E: ClientPartyEnv + ?Sized>(e: &mut E, position: Vec3, yaw: f32) {
    let yaw = quiet(yaw).to_bits();
    for i in 0..at::POINTS as usize {
        let p = FOLLOW + i * at::POINT_SIZE;
        set_vec(e, p, position);
        e.party_write(p + at::YAW, yaw);
    }
    e.party_write(FOLLOW + at::FILLED, 0);
    e.party_write(FOLLOW + at::HEAD, 0);
}

pub fn construct<E: ClientPartyEnv + ?Sized>(e: &mut E) {
    for i in 0..at::POINTS as usize {
        let p = FOLLOW + i * at::POINT_SIZE;
        for off in [0x0, 0x4, 0x8, 0x10, 0x14, 0x18, 0x1c, 0x20, 0x24, 0xc] {
            e.party_write(p + off, 0);
        }
    }
    reset(e, [0.0; 3], 0.0);
}

// --- ProcessPoint ------------------------------------------------------------------------------

/// The point is tested against the trail's last point with TestDirectLine (from the last point to
/// the new one, as the leader's creature): a clear line (or one blocked only by a party member)
/// just remembers the point as the last one taken; a blocked one first writes the last point
/// taken as a trail point (the corner the leader went round). Then the point itself goes on the
/// trail when it is a quarter of a metre (squared) from the last point or the line wasn't clear.
/// With three or more points filled, the point before the newest gets each follower's corrected
/// spot (its formation offset turned by the newest point's yaw), the trail is smoothed when the
/// furthest follower is 7 m off it or a follower's pace has reached 100, and a follower whose
/// creature has no follow action (0x3d) takes its follow point as the point it heads for.
///
/// Nothing at all happens past the static's first set-up and the "no points" copy when the
/// leader's slot has no server creature.
pub fn process_point<E: ClientPartyEnv + ?Sized>(e: &mut E, point: Vec3, yaw: f32) -> Answer<()> {
    let last = before(head(e));
    {
        let s = e.statics();
        if s.once & 1 == 0 {
            s.once |= 1;
            s.last_point = [0; 3];
        }
    }
    let d = sub(point, self::point(e, last)?);
    let distance = dot(d, d);
    let leader = dword(e, layout::slot(0, layout::ID));
    let sid = e.client_to_server(leader)?;
    let creature = e.server_creature(sid)?;
    if int(e, FOLLOW + at::FILLED) == 0 {
        e.statics().last_point = point.map(f32::to_bits);
    }
    let Some(creature) = creature else { return Ok(()) };
    let radius = quiet(e.walk_radius(creature)?);
    let height = quiet(e.walk_height(creature)?);
    let from = self::point(e, last)?;
    let mut hit = INVALID;
    let result = e.test_direct_line(leader, from, point, radius, height, Some(&mut hit))?;
    let hit_is_party = if result == -3 && hit != INVALID {
        let cid = e.server_to_client(hit)?;
        party::is_party_member(e, cid)
    } else {
        false
    };
    if result == 1 || hit_is_party {
        let s = e.statics();
        s.last_point = point.map(f32::to_bits);
        s.last_yaw = quiet_bits(yaw.to_bits());
    } else {
        let h = head(e);
        let corner = e.statics().last_point;
        let at = path_data(h)?;
        for (i, c) in corner.iter().enumerate() {
            e.party_write(at + 4 * i, *c);
        }
        advance_head(e);
        let s = e.statics();
        s.last_point = point.map(f32::to_bits);
        s.last_yaw = quiet_bits(yaw.to_bits());
    }
    if !(w(distance) >= QUARTER) && result == 1 {
        return Ok(());
    }
    let at = path_data(head(e))?;
    set_vec(e, at, point);
    e.party_write(path_data(head(e))? + at::YAW, quiet_bits(yaw.to_bits()));
    advance_head(e);
    if int(e, FOLLOW + at::FILLED) < at::POINTS {
        let filled = int(e, FOLLOW + at::FILLED);
        e.party_write(FOLLOW + at::FILLED, filled.wrapping_add(1) as u32);
    }
    if int(e, FOLLOW + at::FILLED) < 3 {
        return Ok(());
    }
    // The three newest points: A (the one just written), B before it, C before that.
    let i = before(head(e));
    let yaw_a = quiet(point_yaw(e, i)?);
    let i = before(i);
    let b_index = i;
    let b = self::point(e, i)?;
    let i = before(i);
    let _c = self::point(e, i)?;
    let shortcut = e.rotation_shortcut();
    for follower in 1..3 {
        let offset = vec(e, layout::slot(follower, layout::OFFSET));
        // The code also turns the offset by B's yaw and adds both turns to A, B and C; only B
        // plus the turn by A's yaw is stored.
        let turned = turn(z_turn(yaw_a), offset, shortcut);
        let spot = [0, 1, 2].map(|k| r(w(turned[k]) + w(b[k])));
        let field = if follower == 1 { at::FOLLOWER_1 } else { at::FOLLOWER_2 };
        set_vec(e, path_data(b_index)? + field, spot);
    }
    if e.smoothing() && int(e, layout::COUNT) > 1 {
        let furthest = furthest_follower(e);
        let off_trail = point_on_line_distance_from_leader(e, furthest, true)?;
        let fast = |e: &E, slot: i32| w(quiet(float(e, layout::slot(slot, layout::PACE)))) >= PACE_FAST;
        // 49 m squared off the trail; else count 2 with follower 1 fast, or count 3 with both fast
        // (count 2 with follower 1 slow falls through to the count-3 test, which fails).
        let smooth = w(off_trail) >= FAR
            || (int(e, layout::COUNT) == 2 && fast(e, 1))
            || (int(e, layout::COUNT) == 3 && fast(e, 1) && fast(e, 2));
        if smooth {
            smooth_follow_path(e)?;
        }
    }
    for follower in 1..3 {
        let id = dword(e, layout::slot(follower, layout::ID));
        if id == INVALID {
            continue;
        }
        let sid = e.client_to_server(id)?;
        let Some(c) = e.server_creature(sid)? else { continue };
        if e.has_action(c, party::FOLLOW_ACTION)? {
            continue;
        }
        let path = dword(e, layout::slot(follower, layout::FOLLOW_PATH));
        e.party_write(layout::slot(follower, layout::HEAD_PATH), path);
        for k in 0..3 {
            let v = dword(e, layout::slot(follower, layout::FOLLOW_POINT) + 4 * k);
            e.party_write(layout::slot(follower, layout::HEAD_POINT) + 4 * k, v);
        }
    }
    Ok(())
}

// --- SmoothFollowPath --------------------------------------------------------------------------

/// CSWPartyFollowDataArray::SmoothFollowPath: the trail from the place the
/// nearer follower heads for up to the newest point is walked again with straight lines where the
/// leader can walk them (TestDirectLine as the leader, a party member in the way counting as
/// clear), then laid back onto the trail from that place on at most 1 m a step, each point facing
/// the way it was reached; then the followers' points are worked out again
/// (RecaulateFollowPoint).
///
/// Two of the game's slips are kept: the two "can the follower see the newest point" tests both
/// test from the **leader's** position (the code asks for the followers' creatures with the
/// leader's ids), and the hit report of the second test is the first's, not made again.
pub fn smooth_follow_path<E: ClientPartyEnv + ?Sized>(e: &mut E) -> Answer<()> {
    let mut buffer = [[0.0f32; 3]; BUFFER];
    let mut n = 0usize;
    let last = before(head(e));
    let leader = dword(e, layout::slot(0, layout::ID));
    let sid = e.client_to_server(leader)?;
    let Some(walker) = e.server_creature(sid)? else { return Ok(()) };
    if !(0..at::POINTS).contains(&last) {
        // GetPathData would complain and the loop below could run round forever.
        return Err(Left);
    }
    let _newest = point(e, last)?;
    // Test direct line from each occupied follower's own position to the newest trail point.
    for follower in [1, 2] {
        let fid = dword(e, layout::slot(follower, layout::ID));
        if fid == INVALID {
            continue;
        }
        let fsid = e.client_to_server(fid)?;
        let Some(c) = e.server_creature(fsid)? else { continue };
        let radius = quiet(e.walk_radius(c)?);
        let height = quiet(e.walk_height(c)?);
        let from = e.creature_position(c)?;
        let to = point(e, last)?;
        let mut hit = INVALID;
        let mut result = e.test_direct_line(fid, from, to, radius, height, Some(&mut hit))?;
        let cid = e.server_to_client(hit)?;
        if result == -3 && party::is_party_member(e, cid) {
            result = 1;
        }
        if result == 1 {
            e.party_write(layout::slot(follower, layout::FOLLOW_PATH), last as u32);
        }
    }
    let nearer = nearer_follower(e);
    let mut start = int(e, layout::slot(nearer, layout::HEAD_PATH));
    if !(0..at::POINTS).contains(&start) {
        start = 0;
    }
    buffer[n] = point(e, start)?;
    n += 1;
    let mut cursor = start + 1;
    if cursor >= at::POINTS {
        cursor = 0;
    }
    let mut ok = 1i32;
    let mut last_ok = cursor;
    let mut rounds = 0u32;
    loop {
        if ok == 0 || cursor == last || last == start || n >= 200 {
            break;
        }
        rounds += 1;
        if rounds > LOOP_CAP {
            return Err(Left);
        }
        let mut hit2 = INVALID;
        let p = point(e, cursor)?;
        let d1 = sub(buffer[n - 1], p);
        let d2 = sub(buffer[n - 1], p);
        if !(w(dot(d2, d1)) > NEAR_ZERO) {
            ok = 1;
        } else {
            let radius = quiet(e.walk_radius(walker)?);
            let height = quiet(e.walk_height(walker)?);
            let to = point(e, cursor)?;
            ok = e.test_direct_line(leader, buffer[n - 1], to, radius, height, Some(&mut hit2))?;
        }
        let cid = e.server_to_client(hit2)?;
        if ok == -3 && party::is_party_member(e, cid) {
            ok = 1;
        }
        if ok == 1 {
            last_ok = cursor;
            cursor += 1;
            if cursor >= at::POINTS {
                cursor = 0;
            }
            continue;
        }
        let corner = point(e, last_ok)?;
        let previous = buffer[n - 1];
        if previous[0] == corner[0] && previous[1] == corner[1] && previous[2] == corner[2] {
            buffer[n] = point(e, cursor)?;
            n += 1;
            cursor += 1;
            if cursor >= at::POINTS {
                cursor = 0;
            }
        } else {
            buffer[n] = corner;
            n += 1;
        }
        if n >= 200 {
            break;
        }
    }
    if n < 200 {
        let radius = quiet(e.walk_radius(walker)?);
        let height = quiet(e.walk_height(walker)?);
        let to = point(e, cursor)?;
        let result = e.test_direct_line(leader, buffer[n - 1], to, radius, height, None)?;
        if result == 1 {
            buffer[n] = point(e, cursor)?;
            n += 1;
        } else {
            buffer[n] = point(e, last_ok)?;
            n += 1;
            buffer[n] = point(e, cursor)?;
            n += 1;
        }
    }
    let mut i = 0usize;
    let mut previous = point(e, start)?;
    e.party_write(FOLLOW + at::HEAD, start as u32);
    while i < n {
        let d = sub(buffer[i], previous);
        let p = if !(w(dot(d, d)) > ONE) {
            let p = buffer[i];
            i += 1;
            p
        } else {
            add(previous, scale(normalize(d), 1.0))
        };
        let at = path_data(head(e))?;
        set_vec(e, at, p);
        let yaw = if d[0] == 0.0 && d[1] == 0.0 && d[2] == 0.0 {
            quiet(point_yaw(e, head(e))?)
        } else {
            yaw(normalize(sub(p, previous)))
        };
        e.party_write(path_data(head(e))? + at::YAW, quiet_bits(yaw.to_bits()));
        advance_head(e);
        previous = p;
    }
    let s = e.statics();
    s.smooth_count = s.smooth_count.wrapping_add(6);
    if (s.smooth_count as i32) > 0x28 {
        s.smooth_count = 0;
    }
    party::recalculate_follow_point(e)
}

// --- the followers on the trail ----------------------------------------------------------------

/// The two followers' heading points as trail positions counted from the head: each slot's
/// heading index, plus 100 when it is behind the
/// head (and not -1).
fn follower_paths<E: ClientPartyEnv + ?Sized>(e: &E) -> (i32, i32) {
    let mut one = -1;
    let mut two = -1;
    if dword(e, layout::slot(1, layout::ID)) != INVALID {
        one = int(e, layout::slot(1, layout::HEAD_PATH));
    }
    if dword(e, layout::slot(2, layout::ID)) != INVALID {
        two = int(e, layout::slot(2, layout::HEAD_PATH));
    }
    let h = head(e);
    if h > one && one != -1 {
        one = one.wrapping_add(100);
    }
    if h > two && two != -1 {
        two = two.wrapping_add(100);
    }
    (one, two)
}

/// Returns the follower nearer the newest point among occupied follower slots.
pub fn nearer_follower<E: ClientPartyEnv + ?Sized>(e: &E) -> i32 {
    let (one, two) = follower_paths(e);
    if one == -1 && two != -1 {
        2
    } else if two == -1 && one != -1 {
        1
    } else if one > two {
        1
    } else {
        2
    }
}

/// CSWPartyFollowDataArray::FindFurthestPartyMemeber_Current: the occupied follower further back
/// along the trail (ignoring empty `INVALID` slots so 2-member parties select slot 1).
pub fn furthest_follower<E: ClientPartyEnv + ?Sized>(e: &E) -> i32 {
    let (one, two) = follower_paths(e);
    if one == -1 && two != -1 {
        2
    } else if two == -1 && one != -1 {
        1
    } else if one < two {
        1
    } else {
        2
    }
}

pub fn point_on_line_distance_from_leader<E: ClientPartyEnv + ?Sized>(e: &mut E, slot: i32, squared: bool) -> Answer<f32> {
    let leader = party::get_character(e, 0)?.ok_or(Left)?;
    let at = layout::SLOT0 as i64 + slot as i64 * layout::SLOT as i64 + layout::HEAD_POINT as i64;
    if at < 0 || at as usize + 12 > layout::PARTY_SIZE {
        return Err(Left);
    }
    let d = sub(vec(e, at as usize), e.client_position(leader)?);
    let distance = dot(d, d);
    if squared { Ok(distance) } else { Ok(sqrt_f(distance)) }
}

// --- points back along the trail ---------------------------------------------------------------

pub fn point_back_from_start<E: ClientPartyEnv + ?Sized>(e: &mut E, distance: f32, out: &mut Vec3, index: &mut i32, slot: i32) -> Answer<bool> {
    let last = before(head(e));
    if int(e, FOLLOW + at::FILLED) < 3 {
        *index = 0;
        *out = [0.0; 3];
        return Ok(false);
    }
    let mut current = point(e, last)?;
    let mut left_count = int(e, FOLLOW + at::FILLED);
    let mut stop = -1;
    if slot != 0 {
        let at = layout::SLOT0 as i64 + slot as i64 * layout::SLOT as i64 + layout::HEAD_PATH as i64;
        if at < 0 || at as usize + 16 > layout::PARTY_SIZE {
            return Err(Left);
        }
        stop = int(e, at as usize);
    }
    let mut rest = quiet(distance);
    let mut i = last;
    *index = last;
    loop {
        if left_count < 0 {
            break;
        }
        if !(w(rest) > 0.0) {
            break;
        }
        if slot != 0 && i == stop {
            *index = i;
            *out = current;
            return Ok(true);
        }
        *index = i;
        i = before(i);
        left_count = left_count.wrapping_sub(1);
        let p = point(e, i)?;
        let d = sub(p, current);
        let squared = dot(d, d);
        let reach = r(w(rest) * w(rest));
        // `fld squared; fld reach; fcompp; test ah, 0x41; jp`: on when reach > squared or unordered.
        if reach <= squared {
            let step = scale(normalize(d), rest);
            *out = add(current, step);
            return Ok(true);
        }
        rest = r(w(rest) - w(sqrt_f(squared)));
        current = point(e, i)?;
    }
    if left_count < 0 {
        *out = [0.0; 3];
        return Ok(false);
    }
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
pub fn walk_along<E: ClientPartyEnv + ?Sized>(e: &mut E, distance: f32, from: Vec3, start: i32, target: Vec3, target_index: i32, out: &mut Vec3, out_index: &mut i32) -> Answer<f32> {
    let mut rest = quiet(distance);
    let mut index = start;
    let mut done = false;
    let mut current = from;
    *out = from;
    let mut rounds = 0u32;
    while w(rest) > 0.0 && !done {
        rounds += 1;
        if rounds > LOOP_CAP {
            return Err(Left);
        }
        let p = point(e, index)?;
        let d = sub(p, current);
        let span = length(d);
        let unit = normalize(d);
        // `fld span; fld rest; fcompp; test ah, 0x41; jne`: rest <= span (or unordered) takes rest.
        let step = quiet(if rest <= span || rest.is_nan() || span.is_nan() { rest } else { span });
        let s = scale(unit, step);
        *out = [r(w(out[0]) + w(s[0])), r(w(out[1]) + w(s[1])), r(w(out[2]) + w(s[2]))];
        let t = sub(target, from);
        let reach = r(w(distance) * w(distance));
        // `fld reach; fcompp` against dot(t, t); `test ah, 1; jne` walks on when reach < it.
        let gap = dot(t, t);
        if !(reach < gap || reach.is_nan() || gap.is_nan()) {
            *out = target;
            index = target_index;
            *out_index = target_index;
            let _ = length(sub(target, from));
            break;
        }
        // `fld rest; fld span; fcompp; test ah, 0x41; jp`: on to the next point when span <= rest.
        if span <= rest {
            current = point(e, index)?;
            index += 1;
            if index >= at::POINTS {
                index = 0;
            }
            let h = head(e);
            if index == h.wrapping_sub(1) {
                done = true;
            }
            if index == 99 && head(e) == 0 {
                done = true;
            }
        }
        rest = r(w(rest) - w(step));
    }
    *out_index = index;
    Ok(rest)
}
