//! Where the party stands when a module has loaded: `CSWPartyTable::PositionParty` and
//! the client function it starts with, `CSWParty::ResetAllFollowData`, offset for
//! offset and step by step.
//!
//! PositionParty is a table function that works on the client's party (`CSWParty`, the follow
//! data) and the server's creatures: [`Placement`] is the part of the client party it reads and
//! writes (a field by its offset, as [`crate::Table`] does the table) and the few game calls
//! that are not [`crate::World`]'s. The rotation of the formation offset is the game's float
//! sequence (every temporary stored as a float, the sums at double precision in the order the
//! instructions add them): `tests/x87.rs` runs the same instructions on the FPU and compares
//! the bits.
//!
//! Layout: the game's (three client slots, two members). The DLL declines the layouts
//! `party_slots = 4` and `party_max = 3` make (their code patches change these functions).

use crate::table::{member, member_count, set_solo_mode};
use crate::{Answer, Left, Vec3, World, at, dword, element, int, members, puppets_at};

/// CSWParty's fields (offsets in the game's layout).
pub mod client {
    /// The first slot's client object id; slot `n` is at `SLOT0 + n * SLOT`.
    pub const SLOT0: usize = 0x24;
    pub const SLOT: usize = 0x88;
    pub const STATE: usize = 0x04;
    pub const POINT: usize = 0x18;
    pub const POINT_FLOAT: usize = 0x24;
    pub const ORIGIN: usize = 0x28;
    pub const INDEX: usize = 0x34;
    pub const OFFSET: usize = 0x38;
    pub const POSITION: usize = 0x5c;
    /// The follow data (CSWPartyFollowDataArray): 100 points of 0x28 bytes (position, then the
    /// yaw ), the write cursors and.
    pub const FOLLOW: usize = 0x2dc;
    pub const POINT_SIZE: usize = 0x28;
    pub const POINTS: i32 = 100;
    pub const CURSORS: [usize; 2] = [0xfa4, 0xfa8];
    /// The slots the game's code has.
    pub const SLOTS: i32 = 3;

    /// Slot `n`'s field at `field` (a `SLOT0 + ...` offset above, from the slot's start).
    pub const fn slot(n: i32, field: usize) -> usize {
        SLOT0 + SLOT * n as usize + field
    }
}

/// The follow state a reset leaves in a slot.
pub const FOLLOW_RESET: u32 = 0xffff_ffff;
/// ComputeSafeLocation's radius for the members and the puppets and for the slot
/// characters a reset finds standing in an unsafe place.
pub const MEMBER_RADIUS: f32 = 10.0;
pub const RESET_RADIUS: f32 = 5.0;
/// The floats' constants: DegToRad's multiplier (the float nearest pi / 180 as a
/// double), Yaw's, the 2.0 the rotation uses.
pub const DEG_TO_RAD: f64 = 0.017453292_f32 as f64;
pub const RAD_TO_DEG: f64 = 57.2957763671875;

/// The client party and the game calls PositionParty and ResetAllFollowData make besides the
/// [`World`]'s.
pub trait Placement: World {
    /// A dword of the client party (`CClientExoApp::GetSWParty`), at an offset of the game's
    /// layout. In a recording world, what the lift has written reads back.
    fn client_read(&self, at: usize) -> u32;
    /// A dword of the client party written.
    fn client_write(&mut self, at: usize, value: u32);
    /// `CSWPartyFollowDataArray::Reset(position, yaw)` on the party's follow data:
    /// all 100 points take the position and the yaw, both write cursors go to 0.
    fn reset_follow_points(&mut self, position: Vec3, yaw: f32);
    /// The server creature behind the client object id in a slot (`ClientToServerObjectId`,
    /// then `GetCreatureByGameObjectID`): None for none.
    fn slot_creature(&self, slot: i32) -> Answer<Option<u32>>;
    /// `[creature + 0x380]-> = 0` and `-> = OBJECT_INVALID` (the creature's walk
    /// state, which ResetAllFollowData clears for every slot character).
    fn clear_walk_state(&mut self, id: u32) -> Answer<()>;
    /// `CServerExoApp::TestSafeLocation(id, &position)`.
    fn test_safe_location(&self, id: u32, position: Vec3) -> Answer<bool>;
    /// `CServerExoApp::ComputeSafeLocation(position, radius, id, 1, out)`: with the line test
    /// (`out` as the call leaves it).
    fn safe_location_lined(&mut self, position: Vec3, radius: f32, id: u32, out: &mut Vec3) -> Answer<()>;
}

// --- the game's float steps ------------------------------------------------------------------

/// Yaw: a direction's heading in degrees: the CRT's atan2(-x, y) stored as a float
/// times 57.2957763671875 at double precision, stored as a float; 0 when x and y are both 0.
pub fn yaw(v: Vec3) -> f32 {
    if v[1] == 0.0 && v[0] == 0.0 {
        return 0.0;
    }
    let heading = ((-v[0]) as f64).atan2(v[1] as f64) as f32;
    (heading as f64 * RAD_TO_DEG) as f32
}

/// DegToRad: the angle times 0.01745329238474369, stored as a float.
pub fn deg_to_rad(degrees: f32) -> f32 {
    (degrees as f64 * DEG_TO_RAD) as f32
}

/// Quaternion::Quaternion((0, 0, 1), angle) as (w, x, y, z): (1, 0, 0, 0) for an
/// angle of 0, else w = cos(angle / 2) and the axis (normalized: a unit z stays) times
/// sin(angle / 2), each stored as a float (the products are `vectorComponentMult`'s, so a
/// negative sine makes -0.0 of the zero components).
pub fn z_quaternion(angle: f32) -> [f32; 4] {
    if angle == 0.0 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let half = (angle as f64 / 2.0) as f32;
    let w = (half as f64).cos() as f32;
    let s = (half as f64).sin() as f32;
    let scale = |a: f32| (a as f64 * s as f64) as f32;
    [w, scale(0.0), scale(0.0), scale(1.0)]
}

/// The rotation PositionParty applies to a formation offset: with w = 1 or
/// -1 the offset itself; else the matrix of the quaternion (w, x, y, z) times the offset, the
/// nine products of the quaternion's components stored as floats, then each component the
/// first term plus the sum of the other two, as the instructions add them, stored as a float.
pub fn rotate(q: [f32; 4], v: Vec3) -> Vec3 {
    let [w, x, y, z] = q;
    if w == 1.0 || w == -1.0 {
        return v;
    }
    let p = |a: f32, b: f32| (a as f64 * b as f64) as f32;
    let (xx, yy, zz) = (p(x, x), p(y, y), p(z, z));
    let (xy, xz, xw, yz, yw, zw) = (p(x, y), p(x, z), p(x, w), p(y, z), p(y, w), p(z, w));
    let [ox, oy, oz] = v.map(f64::from);
    let two = 2.0;
    let d = |f: f32| f as f64;
    let rx = oz * ((d(yw) + d(xz)) * two) + (oy * ((d(xy) - d(zw)) * two) + ox * (1.0 - (d(zz) + d(yy)) * two));
    let ry = oz * ((d(yz) - d(xw)) * two) + (oy * (1.0 - (d(zz) + d(xx)) * two) + ox * ((d(zw) + d(xy)) * two));
    let rz = oz * (1.0 - (d(yy) + d(xx)) * two) + (oy * ((d(xw) + d(yz)) * two) + ox * ((d(xz) - d(yw)) * two));
    [rx as f32, ry as f32, rz as f32]
}

/// `operator*(out, a, b)`: the sum of two vectors, each component
/// the sum at double precision stored as a float.
pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [0, 1, 2].map(|i| (b[i] as f64 + a[i] as f64) as f32)
}

/// Where a follower stands before ComputeSafeLocation moves it: its formation offset turned by
/// the follow data's yaw (degrees) and added to the follow origin.
pub fn follower_spot(origin: Vec3, offset: Vec3, path_yaw: f32) -> Vec3 {
    let turned = rotate(z_quaternion(deg_to_rad(path_yaw)), offset);
    add(origin, turned)
}

// --- the client party's fields -----------------------------------------------------------------

fn vec_at<W: Placement + ?Sized>(w: &W, at: usize) -> Vec3 {
    [0, 1, 2].map(|i| f32::from_bits(w.client_read(at + 4 * i)))
}

fn write_vec<W: Placement + ?Sized>(w: &mut W, at: usize, v: Vec3) {
    for (i, c) in v.iter().enumerate() {
        w.client_write(at + 4 * i, c.to_bits());
    }
}

/// `CSWPartyFollowDataArray::GetPathData(index)`'s yaw. The game checks the
/// index against 0..100, formats an error for one outside and carries on with the pointer it
/// computed anyway: that is Left here.
fn path_yaw<W: Placement + ?Sized>(w: &W, index: i32) -> Answer<f32> {
    if !(0..client::POINTS).contains(&index) {
        return Err(Left);
    }
    Ok(f32::from_bits(w.client_read(client::FOLLOW + index as usize * client::POINT_SIZE + 0xc)))
}

// --- the functions -------------------------------------------------------------------------------

pub fn reset_all_follow_data<W: Placement + ?Sized>(w: &mut W, position: Vec3, yaw: f32) -> Answer<()> {
    w.reset_follow_points(position, yaw);
    for slot in 0..client::SLOTS {
        w.client_write(client::slot(slot, client::STATE), FOLLOW_RESET);
        write_vec(w, client::slot(slot, client::POINT), position);
        w.client_write(client::slot(slot, client::POINT_FLOAT), 0);
        write_vec(w, client::slot(slot, client::ORIGIN), position);
        w.client_write(client::slot(slot, client::INDEX), 0);
    }
    for slot in 0..client::SLOTS {
        let Some(id) = w.slot_creature(slot)? else { continue };
        w.clear_walk_state(id)?;
        let here = w.position(id);
        if !w.test_safe_location(id, here)? {
            let mut out = [0.0f32; 3];
            w.safe_location_lined(here, RESET_RADIUS, id, &mut out)?;
            w.set_position(id, out);
        }
    }
    Ok(())
}

/// `CSWPartyTable::PositionParty`: the client's
/// follow data reset at the player's creature (twice: once before the "don't position" flag is
/// looked at); then, unless is set (a save loaded in place), each member (table order
/// client slot `i + 1`) is put at its formation spot round the leader (the offset in the slot
/// turned by the follow data's yaw, added to the slot's follow origin), moved by
/// ComputeSafeLocation within 10 m without the line test, faces the player's way, and the slot's
/// follow position takes the place; each puppet whose owner has a creature is put near its
/// owner, facing the owner's way; solo mode is switched off (unstealthing the party). The flag
/// is cleared at the end either way.
///
/// The player's creature, a member's creature and a slot past the game's three are dereferenced
/// without a test in the game: Left here (the game would crash).
pub fn position_party<W: Placement + ?Sized>(w: &mut W) -> Answer<()> {
    let pc = w.player_creature();
    if !w.creature_exists(pc) {
        return Err(Left);
    }
    let facing = w.orientation(pc);
    let heading = yaw(facing);
    reset_all_follow_data(w, w.position(pc), heading)?;
    if dword(w, at::DONT_POSITION) == 0 {
        // The one buffer ComputeSafeLocation's answers go to (it starts at the origin; a call
        // that finds no creature leaves what an earlier one left).
        let mut out = [0.0f32; 3];
        reset_all_follow_data(w, w.position(pc), heading)?;
        let mut i = 0;
        while i < member_count(w) {
            let slot = i + 1;
            if (1..client::SLOTS).contains(&slot) {
                let offset = vec_at(w, client::slot(slot, client::OFFSET));
                let origin = vec_at(w, client::slot(slot, client::ORIGIN));
                let index = w.client_read(client::slot(slot, client::INDEX)) as i32;
                out = follower_spot(origin, offset, path_yaw(w, index)?);
            } else if slot >= client::SLOTS {
                // 4-player Co-op / expanded party layout: place trailing followers behind the leader
                // without reading past the 3-slot client array.
                let extra = (slot - client::SLOTS + 1) as f32;
                out = follower_spot(w.position(pc), [0.0, -1.5 * extra, 0.0], heading);
            } else {
                return Err(Left);
            }
            let id = members::get_npc_object(w, member(w, i), 0, 1)?;
            let spot = out;
            w.safe_location(spot, MEMBER_RADIUS, id, &mut out)?;
            if !w.creature_exists(id) {
                return Err(Left);
            }
            w.set_position(id, out);
            if (1..client::SLOTS).contains(&slot) {
                write_vec(w, client::slot(slot, client::POSITION), out);
            }
            w.set_orientation(id, facing);
            i += 1;
        }
        let mut i = 0;
        while i < int(w, at::PUPPET_COUNT) {
            let number = int(w, element(puppets_at(w), i));
            if let Some(owner) = members::puppet_owner(w, number)? {
                let id = dword(w, element(at::PUPPET_OBJECTS, number));
                if w.creature_exists(id) {
                    let spot = w.position(owner);
                    w.safe_location(spot, MEMBER_RADIUS, id, &mut out)?;
                    w.set_position(id, out);
                    let owner_facing = w.orientation(owner);
                    w.set_orientation(id, owner_facing);
                }
            }
            i += 1;
        }
        set_solo_mode(w, 0, 1);
    }
    crate::set_dword(w, at::DONT_POSITION, 0);
    Ok(())
}
