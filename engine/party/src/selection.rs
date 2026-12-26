//! The party selection's placement of the members it adds ( second loop, : the
//! screen's apply, CSWGuiPartySelection's Done and its script's end), step by step and with the client party's
//! follow data.

// The branches mirror the x87 tests (`fcomp` + `test ah,..`), NaN included.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::client_party::{self as cp, ClientPartyEnv, Handle, layout};
use crate::follow_data::{self, add, quiet, turn, z_turn};
use crate::{Answer, Left, Vec3};

/// ComputeSafeLocation's radius for a new member's spot.
pub const SAFE_RADIUS: f32 = 5.0;
/// TestDirectLine's answers that keep the spot: clear, and a creature in the way.
pub const LINE_CLEAR: i32 = 1;
pub const LINE_CREATURE: i32 = -3;
/// The entry's flag the loop sets for a member it placed.
pub const FLAG_EXISTS: u32 = 2;

pub trait SelectionEnv: ClientPartyEnv {
    /// CSWParty::RecaulateFollowPoint on the client party, before the loop: the standalone flow's by default.
    fn recalculate_follow_point(&mut self) -> Answer<()> {
        cp::recalculate_follow_point(self)
    }
    fn spawn_npc(&mut self, npc: i32) -> Answer<u32>;
    fn safe_location(&mut self, spot: Vec3, radius: f32, id: u32) -> Answer<Vec3>;
    /// CSWSCreature::GetClientCreature on a server creature: None for null.
    fn client_of(&mut self, member: Handle) -> Answer<Option<Handle>>;
    fn area_direct_line(&mut self, walker: Handle, from: Vec3, to: Vec3, radius: f32, height: f32) -> Answer<i32>;
    fn set_position(&mut self, member: Handle, at: Vec3) -> Answer<()>;
    fn set_orientation(&mut self, member: Handle, orientation: Vec3) -> Answer<()>;
    fn add_party_member(&mut self, npc: i32, id: u32) -> Answer<()>;
    fn clear_all_actions(&mut self, member: Handle) -> Answer<()>;
    /// CPathfindInformation::ResetWayPointData on the creature's.
    fn reset_way_points(&mut self, member: Handle) -> Answer<()>;
    fn server_set_in_party(&mut self, member: Handle) -> Answer<()>;
    fn ai_update(&mut self, member: Handle) -> Answer<()>;
    fn sees(&mut self, leader: Handle, id: u32) -> Answer<bool>;
    fn add_to_visible_list(&mut self, leader: Handle, id: u32) -> Answer<()>;
    /// The creature's own id (+4).
    fn server_id(&self, member: Handle) -> Answer<u32>;
    fn client_set_in_party(&mut self, client: Handle) -> Answer<()>;
}

/// Where the k-th new member's spot comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// The client party's count when it was read: the slot whose follow data the branch reads.
    pub slot: i32,
    pub spot: Vec3,
    /// The slot's follow point was not (0, 0, 0): the follow branch.
    pub followed: bool,
}

/// A slot field's offset for a slot the code doesn't bound (the count can name slot 3, which reads the formation's
/// bytes as the engine does): Left outside the party.
fn slot_at(slot: i32, field: usize, size: usize) -> Answer<usize> {
    let at = layout::SLOT0 as i64 + slot as i64 * layout::SLOT as i64 + field as i64;
    if at < 0 || at as usize + size > layout::PARTY_SIZE {
        return Err(Left);
    }
    Ok(at as usize)
}

fn vec<E: ClientPartyEnv + ?Sized>(e: &E, at: usize) -> Vec3 {
    [0, 1, 2].map(|i| f32::from_bits(e.party_read(at + 4 * i)))
}

pub fn target<E: ClientPartyEnv + ?Sized>(e: &E, position: Vec3, direction: Vec3, k: i32) -> Answer<Target> {
    let slot = e.party_read(layout::COUNT) as i32;
    if slot == layout::SLOTS {
        // 4-player Co-op fourth member: avoid OOB read into FORMATIONS bytes.
        return Ok(Target { slot, spot: cp::selection_spot(e, position, direction, k.max(slot)), followed: false });
    }
    let offset = vec(e, slot_at(slot, layout::OFFSET, 12)?);
    let point = vec(e, slot_at(slot, layout::FOLLOW_POINT, 12)?);
    if point.iter().all(|&c| c == 0.0) {
        return Ok(Target { slot, spot: cp::selection_spot(e, position, direction, k), followed: false });
    }
    let index = e.party_read(slot_at(slot, layout::FOLLOW_PATH, 4)?) as i32;
    let yaw = quiet(follow_data::point_yaw(e, index)?);
    let turned = turn(z_turn(yaw), offset, e.rotation_shortcut());
    Ok(Target { slot, spot: add(point, turned), followed: true })
}

/// The trail point a member the leader has no direct line to goes to: GetPathData(the slot's
/// follow-path index, read again)'s position, copied.
pub fn fallback_point<E: ClientPartyEnv + ?Sized>(e: &E, slot: i32) -> Answer<Vec3> {
    if slot == layout::SLOTS {
        let last = follow_data::before(e.party_read(layout::FOLLOW + follow_data::at::HEAD) as i32);
        return follow_data::point(e, last);
    }
    let index = e.party_read(slot_at(slot, layout::FOLLOW_PATH, 4)?) as i32;
    follow_data::point(e, index)
}

/// The line test: GetCharacter(0) (the client leader, used without a test: Left for none), its
/// copied, the member's walk radius and height (each through the FPU), TestDirectLine from the spot to it. The
/// answer, and whether it keeps the spot.
pub fn line<E: SelectionEnv + ?Sized>(e: &mut E, member: Handle, spot: Vec3) -> Answer<(i32, bool)> {
    let leader = cp::get_character(e, 0)?.ok_or(Left)?;
    let to = e.client_position(leader)?;
    let radius = quiet(e.walk_radius(member)?);
    let height = quiet(e.walk_height(member)?);
    let answer = e.area_direct_line(member, spot, to, radius, height)?;
    Ok((answer, answer == LINE_CLEAR || answer == LINE_CREATURE))
}

/// What the loop did for one member.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub npc: i32,
    pub id: u32,
    pub target: Target,
    /// TestDirectLine's answer, and whether the member went to the trail point instead.
    pub line: i32,
    pub fallback: bool,
    /// Where SetPosition put it.
    pub at: Vec3,
    /// It had a client creature (CSWCCreature::SetInParty(1) was called: the count grows for the next one).
    pub client: bool,
}

/// The leader as the apply holds it from its start: the server's player creature (GetPlayerCreatureId
/// GetCreatureByGameObjectID), its position and its orientation (copied before
/// RecaulateFollowPoint).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leader {
    pub creature: Handle,
    pub position: Vec3,
    pub orientation: Vec3,
}

pub fn place_member<E: SelectionEnv + ?Sized>(e: &mut E, leader: &Leader, npc: i32, k: i32) -> Answer<Placed> {
    let (position, orientation) = (leader.position, leader.orientation);
    let target = target(e, position, orientation, k)?;
    let id = e.spawn_npc(npc)?;
    let mut spot = e.safe_location(target.spot, SAFE_RADIUS, id)?;
    let member = e.server_creature(id)?.ok_or(Left)?;
    let client = e.client_of(member)?;
    let (answer, keep) = line(e, member, spot)?;
    if !keep {
        let back = fallback_point(e, target.slot)?;
        spot = e.safe_location(back, SAFE_RADIUS, id)?;
    }
    e.set_position(member, spot)?;
    e.set_orientation(member, orientation)?;
    e.add_party_member(npc, id)?;
    e.clear_all_actions(member)?;
    e.reset_way_points(member)?;
    e.server_set_in_party(member)?;
    e.ai_update(member)?;
    let own = e.server_id(member)?;
    if !e.sees(leader.creature, own)? {
        e.add_to_visible_list(leader.creature, own)?;
    }
    if let Some(c) = client {
        e.client_set_in_party(c)?;
    }
    Ok(Placed { npc, id, target, line: answer, fallback: !keep, at: spot, client: client.is_some() })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub party_index: i32,
    pub selected: bool,
    pub flags: u32,
}

/// RecaulateFollowPoint and the second loop: each entry not in the party and picked, in order
/// placed by [`place_member`] with k counting them from 1, its flag 2 set. Stops at the first Left (the engine would
/// read through null there).
pub fn place_new_members<E: SelectionEnv + ?Sized>(e: &mut E, entries: &mut [Entry], leader: &Leader) -> Answer<Vec<Placed>> {
    e.recalculate_follow_point()?;
    let mut k = 1;
    let mut placed = Vec::new();
    for (npc, entry) in entries.iter_mut().enumerate() {
        if entry.party_index != -1 || !entry.selected {
            continue;
        }
        placed.push(place_member(e, leader, npc as i32, k)?);
        k += 1;
        entry.flags |= FLAG_EXISTS;
    }
    Ok(placed)
}
