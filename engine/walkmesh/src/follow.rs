//! The two walks WalkUpdateLocation_QuickWalk hands a creature's move to by its
//! movement state, rewritten from the engine (both are called only from there):
//!
//! - (states 4, 5 and 6): a creature pushed or jumping along the two-point path the
//! effect set up (force push's OnApply sets state 4, force jump's
//! states 5 and 6): `walk_update_location_pushed`
//! - (state 3): a party member following its leader as the client's party steers
//! it (the follow data, the follow modes.. by the entry's kind, the
//! follower's pace kept in the entry): `walk_update_location_follow`.

use crate::Vec3;
use crate::geometry::{add, dot, length, normalize, r, sqrt_f, sub, w};
use crate::mesh::{Bad, Checked};
use crate::pathfind::field;
use crate::walk::{DONE, INVALID, PartyLookup, WALKING, WalkWorld};

/// The party entry's words reads and writes (offsets from the entry, CSWParty
/// + 0x88 * index; `walk::FollowEntry` has the ones the quick walk reads).
pub mod entry {
    /// The follow mode (0 to 10; -1 starts over from where the creature stands, as mode 5).
    pub const KIND: usize = 0x04;
    /// The point the follower heads for.
    pub const HEADING: usize = 0x18;
    /// The follow point.
    pub const POINT: usize = 0x28;
    /// How many steps the follow modes took since the follower last moved (over 50: start
    /// over).
    pub const STEPS: usize = 0x44;
    /// The follower's pace (thousandths of a metre a second), kept between walks.
    pub const PACE: usize = 0x48;
    /// Where the follower last faced (the leader, or its own facing after it moved).
    pub const FACING: usize = 0x4c;
    /// Set to 1.0 each walk.
    pub const F58: usize = 0x58;
    /// Where the follow modes put the follower.
    pub const AT: usize = 0x5c;
    /// Set: is stale (the walk puts the follower's position there first).
    pub const AT_STALE: usize = 0x68;
}

/// The movement state takes as a push (25 m/s over a 5 m arc); 5 and 6 jump.
pub const PUSHED: u32 = 4;
const PUSH_SPEED: f32 = 25.0;
const PUSH_SPAN: f32 = 5.0;
/// A jump covers its segment in 0.33 s.
const JUMP_SECONDS: f64 = 0.330_000_013_113_021_85;
const ARC_SQUARE: f64 = -4.0;
const ARC_LINEAR: f64 = 4.0;

/// The doubles compares and scales with (the floats widened).
const TENTH: f64 = 0.100_000_001_490_116_12;
const MILLI_SQUARED: f64 = 0.001_000_000_047_497_451_3;
const SLOWER: f64 = 0.899_999_976_158_142_1;
const FASTER: f64 = 1.200_000_047_683_715_8;
const FASTEST: f64 = 1.5;
/// a float.
const SHORT_RUN: f32 = 0.6;
/// DegToRad's factor.
const DEGREES: f64 = 0.017_453_292_384_743_69;
/// More follow-mode steps than this in one walk: the game would never come back (Rust gives up).
const MODE_STEPS: u32 = 100_000;

fn info_f<W: WalkWorld + ?Sized>(world: &W, offset: usize) -> f32 {
    f32::from_bits(world.info(offset))
}

fn entry_f<W: WalkWorld + ?Sized>(world: &mut W, index: usize, offset: usize) -> Checked<f32> {
    Ok(f32::from_bits(world.follow_word(index, offset)?))
}

fn entry_v<W: WalkWorld + ?Sized>(world: &mut W, index: usize, offset: usize) -> Checked<Vec3> {
    Ok([entry_f(world, index, offset)?, entry_f(world, index, offset + 4)?, entry_f(world, index, offset + 8)?])
}

fn set_entry_v<W: WalkWorld + ?Sized>(world: &mut W, index: usize, offset: usize, v: Vec3) {
    for (k, c) in v.into_iter().enumerate() {
        world.set_follow_word(index, offset + 4 * k, c.to_bits());
    }
}

// --- : pushed or jumping -------------------------------------------------------------------

/// The push's or jump's speed (metres a second) and the length its arc is measured against: a
/// push 25 over 5; a jump its two-point path's first segment (the smoothed path's first four
/// floats, read without looking at the count) in 0.33 s.
pub fn pushed_speed<W: WalkWorld + ?Sized>(world: &mut W) -> Checked<(f32, f32)> {
    if world.walker_state() == PUSHED {
        return Ok((PUSH_SPEED, PUSH_SPAN));
    }
    let from = [world.smooth(0)?, world.smooth(1)?, 0.0];
    let to = [world.smooth(2)?, world.smooth(3)?, 0.0];
    // Vector::operator-= (to less from), the squares summed inline `(x x + y y) + z z` and
    // stored, the CRT's sqrt stored.
    let d = sub(to, from);
    let span = sqrt_f(dot(d, d));
    Ok((r(w(span) / JUMP_SECONDS), span))
}

/// (no arguments; only QuickWalk calls it, for movement states 4, 5 and
/// 6): the walker carried along its path by a push or a jump. 1 while it goes on, 2 at the end.
pub fn walk_update_location_pushed<W: WalkWorld + ?Sized>(world: &mut W) -> Checked<u32> {
    let (speed, span) = pushed_speed(world)?;
    // `fild qword; fmul speed; fdiv 1000.0; fstp`.
    let distance = r(f64::from(world.walk_elapsed()) * w(speed) / 1000.0);
    // `fcomp 0.0; test ah, 0x44; jnp`: exactly 0 walks nothing (NaN walks).
    if distance == 0.0 {
        return Ok(WALKING);
    }
    world.walk_begins();
    let out = pushed_rest(world, distance, span);
    world.walk_ends();
    out
}

/// from its walk along the path, while its list of subareas crossed exists.
fn pushed_rest<W: WalkWorld + ?Sized>(world: &mut W, distance: f32, span: f32) -> Checked<u32> {
    let mut position = [0.0f32; 3];
    let mut facing = [0.0f32; 3];
    let mover = world.mover();
    let ended = world.walk_distance(&mover, distance, &mut position, &mut facing)?;
    if !ended {
        world.update_subareas(position);
        let covered = world.walk_covered();
        let t = r(w(covered) / w(span));
        // `fldz; fmul -4.0; fmul t; fmul t; fldz; fmul 4.0; fmul t; faddp; fstp`.
        let rise = r(0.0f64 * ARC_SQUARE * w(t) * w(t) + 0.0f64 * ARC_LINEAR * w(t));
        follow_point_if_player(world, &mover, position);
        world.set_position(position);
        world.set_walk_covered(r(w(distance) + w(covered)));
        world.set_walk_rise(rise);
        return Ok(WALKING);
    }
    follow_point_if_player(world, &mover, position);
    world.set_position(position);
    world.set_walk_covered(0.0);
    Ok(DONE)
}

/// GetPlayerCreatureId against the walker's id: the player's push feeds the party's follow data
/// (ProcessPoint(position, Yaw, the request's radius)).
fn follow_point_if_player<W: WalkWorld + ?Sized>(world: &mut W, mover: &crate::walk::Mover, position: Vec3) {
    if mover.id == world.player_creature() {
        let third = info_f(world, field::RADIUS);
        world.process_follow_point_by(position, mover.facing, third);
    }
}

// --- : following the leader ----------------------------------------------------------------

/// The follower's speed before the factor (thousandths of a metre a second): `m` the squared
/// distance from the point it heads for to the follow point, `n` from where the modes put it to
/// the follow point. Far off (m >= 16 or n >= 100): the leader's rate (GetCharacter(0)
/// times 1000) unless that is at or below 0.1 (then its running speed) or below its running
/// speed. Near: the leader's rate times 1000 when above 0.1; else, while the point it heads for
/// is a millimetre's square off the follow point, its kept pace unless 0.9 of its walking speed
/// is as fast; else its running speed, 0.6 of it within 2 m.
fn follow_speed<W: WalkWorld + ?Sized>(world: &mut W, index: usize, m: f32, n: f32, heading: Vec3, point: Vec3) -> Checked<f32> {
    // `fcomp 16.0; test ah, 1; je` then `fcomp 100.0; test ah, 1; jne`.
    if m >= 16.0 || n >= 100.0 {
        let rate = world.leader_rate()?;
        // `fcomp 0.1; test ah, 0x41; jne`: at or below a tenth (or NaN) runs.
        if !(w(rate) > TENTH) {
            return Ok(world.run_speed());
        }
        let rate = world.leader_rate()?;
        let run = world.run_speed();
        // `fld rate; fmul 1000.0; fcompp; test ah, 5; jp`: below the running speed (ordered)
        // runs.
        if w(rate) * 1000.0 < w(run) {
            return Ok(world.run_speed());
        }
        return Ok(r(w(world.leader_rate()?) * 1000.0));
    }
    let rate = world.leader_rate()?;
    if w(rate) > TENTH {
        return Ok(r(w(world.leader_rate()?) * 1000.0));
    }
    // dotProd (stored) of the point it heads for less the follow point; `test ah, 1; jne`.
    let off = sub(heading, point);
    if w(dot(off, off)) >= MILLI_SQUARED {
        let pace = entry_f(world, index, entry::PACE)?;
        let walk = world.walk_speed();
        // `fmul 0.9; fcomp qword pace; test ah, 5; jp`: the pace when 0.9 of the walking speed
        // is below it (ordered).
        if w(walk) * SLOWER < w(pace) {
            return Ok(pace);
        }
        return Ok(r(w(world.walk_speed()) * SLOWER));
    }
    // `fcomp 4.0; test ah, 0x41; jp`: within 2 m (ordered) runs at 0.6.
    if m <= 4.0 {
        return Ok(r(w(world.run_speed()) * w(SHORT_RUN)));
    }
    Ok(world.run_speed())
}

/// : a party
/// member following its leader. 1 while it walks on, 2 for the leader itself.
pub fn walk_update_location_follow<W: WalkWorld + ?Sized>(world: &mut W) -> Checked<u32> {
    let Some(index) = world.party_index(PartyLookup::ByServerId) else {
        return Ok(WALKING);
    };
    if index == 0 {
        return Ok(DONE);
    }
    if world.follow_debug() {
        return Err(Bad);
    }
    if world.follow_word(index, entry::AT_STALE)? != 0 {
        let at = world.walker_position();
        set_entry_v(world, index, entry::AT, at);
        world.set_follow_word(index, entry::AT_STALE, 0);
    }
    let elapsed = world.walk_elapsed();
    // `fild qword; fcomp 0.0; test ah, 0x44; jp`: no time, nothing.
    if elapsed == 0 {
        return Ok(WALKING);
    }
    let heading = entry_v(world, index, entry::HEADING)?;
    let point = entry_v(world, index, entry::POINT)?;
    let at = entry_v(world, index, entry::AT)?;
    let to_point = sub(point, heading);
    let m = dot(to_point, to_point);
    let modes_off = sub(point, at);
    let n = dot(modes_off, modes_off);
    let mut speed = follow_speed(world, index, m, n, heading, point)?;
    let cap = speed;
    // `fcomp 1.0; test ah, 0x41; jp` and `fcomp 225.0`: within a metre, 15 m, beyond (NaN).
    let factor = if m <= 1.0 {
        SLOWER
    } else if m <= 225.0 {
        FASTER
    } else {
        FASTEST
    };
    speed = r(w(speed) * factor);
    // `fild qword; fmul speed; fdiv 1e6; fstp`.
    let mut distance = r(f64::from(elapsed) * w(speed) / 1_000_000.0);
    let start = world.walker_position();
    // (ClientToServerObjectId of the other follower's entry +0: read, never used.)
    if !world.in_area() {
        // The game would write through GetArea's 0 next.
        return Err(Bad);
    }
    world.set_info(field::IGNORE + 4, INVALID);
    world.set_area_walker();
    world.set_follow_word(index, entry::F58, 1.0f32.to_bits());
    let mut answer = WALKING;
    let mut steps = 0u32;
    // `fcomp 0.0; test ah, 1; jne`: on while the distance isn't below 0 (NaN stops).
    while answer == WALKING && distance >= 0.0 {
        steps += 1;
        if steps > MODE_STEPS {
            return Err(Bad);
        }
        let count = world.follow_word(index, entry::STEPS)?;
        world.set_follow_word(index, entry::STEPS, count.wrapping_add(1));
        // The jump table at on kind + 1 (above 11: nothing).
        match world.follow_word(index, entry::KIND)? {
            u32::MAX => {
                let here = world.walker_position();
                set_entry_v(world, index, entry::AT, here);
                world.set_follow_word(index, entry::KIND, 5);
            }
            kind @ 0..=10 => {
                answer = world.follow_mode(index, kind, &mut distance)?;
                if kind >= 6 {
                    world.set_follow_word(index, entry::STEPS, 0);
                }
            }
            _ => {}
        }
        // `cmp, 0x32; setg`.
        if world.follow_word(index, entry::STEPS)? as i32 > 0x32 {
            world.set_follow_word(index, entry::KIND, u32::MAX);
            world.set_follow_word(index, entry::STEPS, 0);
        }
    }
    let at = entry_v(world, index, entry::AT)?;
    let here = world.walker_position();
    let off = sub(at, here);
    let radius = info_f(world, field::RADIUS);
    let height = info_f(world, field::HEIGHT);
    let mut now = here;
    // dotProd (stored); `fcomp 0.001; test ah, 1; jne`: a millimetre's square or more (ordered).
    if w(dot(off, off)) >= MILLI_SQUARED {
        if world.test_direct_line(at, here, radius, height)? {
            // Half the way (each `fmul 0.5` stored, z 0), `operator*` (here + half), its height
            // ComputeHeight(point, 1, 0, 0)'s (stored into the point's z at).
            let half = [r(w(off[0]) * 0.5), r(w(off[1]) * 0.5), 0.0];
            let mut to = add(here, half);
            to[2] = world.compute_height(to)?;
            world.set_position(to);
            now = to;
        } else if world.safe_spot(at)? {
            world.set_position(at);
            now = at;
        } else {
            let count = world.follow_word(index, entry::STEPS)?;
            world.set_follow_word(index, entry::STEPS, count.wrapping_add(1));
        }
    } else if world.test_direct_line(at, here, radius, height)? {
        world.set_position(at);
        now = at;
    }
    world.follow_moved(start, now);
    // The move seen from above (both z 0), its length.
    let delta = sub([now[0], now[1], 0.0], [start[0], start[1], 0.0]);
    let moved = length(delta);
    let (leader, leader_at) = world.leader_client()?;
    let toward = normalize(sub(leader_at, now));
    // `fcomp 0.0; test ah, 0x44; jp` on x, then y: still only when both are exactly 0.
    if delta[0] == 0.0 && delta[1] == 0.0 {
        let facing = world.mover().facing;
        let c = dot(toward, facing);
        let turn = world.head_turn()?;
        let cosine = r(w(r(w(turn) * DEGREES)).cos());
        // `fld c; fld cos; fcompp; test ah, 0x41; jne` / `test ah, 1; je`, then `fchs; ...
        // test ah, 0x41; jne` / `jp`: within the head's turn.
        if (cosine > c && c >= 0.0) || (c > -cosine && c <= 0.0) {
            set_entry_v(world, index, entry::FACING, toward);
        }
        world.look_at(leader);
    } else {
        world.look_at(INVALID);
        let facing = normalize(delta);
        world.set_orientation(facing);
        world.set_follow_word(index, entry::STEPS, 0);
        set_entry_v(world, index, entry::FACING, facing);
    }
    let went = w(moved) * 1_000_000.0 / f64::from(elapsed);
    let went_f = r(went);
    let held = entry_f(world, index, entry::PACE)?;
    // `fcomp 0.0001; test ah, 0x41; jp`: above (or NaN) averaged with the pace kept, the
    // quotient unstored: `fadd pace; fstp; fdiv 2.0; fstp`.
    let mut pace = if w(went_f) <= 0.0001 { went_f } else { r(w(r(went + w(held))) / 2.0) };
    // `fcomp 10.0; test ah, 5; jp`: below 10 (ordered) stood.
    if w(pace) < 10.0 {
        pace = 0.0;
    }
    // `fld cap; fld pace; fcompp; test ah, 0x41; jne`: the pace unless it is above the cap.
    if pace > cap {
        pace = cap;
    }
    world.set_follow_word(index, entry::PACE, pace.to_bits());
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_jump_arc_is_signed_zero_and_nan_past_infinity() {
        let rise = |t: f32| r(0.0f64 * ARC_SQUARE * w(t) * w(t) + 0.0f64 * ARC_LINEAR * w(t));
        // -0 * t^2 + 0 * t: +0 for t >= 0, -0 below.
        assert_eq!(rise(0.5).to_bits(), 0);
        assert_eq!(rise(0.0).to_bits(), 0);
        assert_eq!(rise(-0.25).to_bits(), 0x8000_0000);
        assert!(rise(f32::INFINITY).is_nan());
    }
}
