//! The walk's step test (`BumpFriends(friend, to, from)`) and the drive
//! (`BumpFriends(friend, from, to)`) call it with the creature NoCreaturesOnLine named; the
//! client's SetPrecalculatedPosition calls it too. Its two points are the line `a`→`b` the friend
//! is projected onto; the search in a direction starts from `b`.
//!
//! **BumpFriends(friend, a, b)**, when the test passes:
//! 1. The friend's position; the step d = (friend's personal space + 0.1) + walker's personal
//! space (each stored; personal space is the request's +8, 0.1 the double 0.10000000149011612).
//! 2. lineproject(a, b, friend's position); the way from that point to the
//! friend normalized; the target `point + way * d`.
//! 3. The walker is put at the projected point (SetPosition(point, 1, 0, 0)) for what follows, its
//! own position saved.
//! 4. The heights: the lower of the friend's z and the target's (`fcompp; test ah, 0x41; jne`:
//! the friend's when not above, NaN included) less 0.1 and plus the friend's height.
//! 5. ComputeSafeLocation(target, 5.0, the friend's request, 1, &target) on the walker's area and
//! (friend's position, target, low, high, friend's radius, OBJECT_INVALID, &out, 0, 1
//! 0) == 1 (no door in the way). Both: unless the friend's queue holds a move (kind 1) or a
//! move-to-object check (0x11, the word at +0), ClearAllActions(1) on the friend and a move to
//! the target at the head of its queue (new group, its area's id, no target, run); the walker put
//! back (SetPosition(saved, 1, 1, 0)); 1.
//! 6. Else ComputeSafeLocationInDirection(b, -(walker's facing), 4.0, the friend's request, 1, &out)
//! on the walker's area == 1: the friend put there (SetPosition(out, 1, 1, 0)), for a party
//! member its client party entry's kind (+4, GetIndex by ServerToClientObjectId, unchecked) set
//! to 0, the walker put back; 1. Otherwise the walker put back; 0.
//!
//! Two debug strings are formatted on the way ("Bump! %x (%s) bumps %x (%s)", "Bumped %x ends up at
//! %f,%f") and thrown away.

use crate::geometry::{normalize, r, sub, w};
use crate::mesh::{Bad, Checked};
use crate::move_to_point::MoveAction;
use crate::Vec3;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;
/// 0.1 as a float, widened.
pub const SLACK: f64 = 0.1f32 as f64;
pub const SAFE_REACH: f32 = 5.0;
pub const SIDE_REACH: f32 = 4.0;
pub const FRIENDLY: i32 = 10;
/// The queue heads won't bump: attack, cast, item cast, combat.
pub const BUSY_KINDS: [u32; 4] = [0xc, 0x3f, 0xf, 0x2e];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BumpCreature {
    pub id: u32,
    pub position: Vec3,
    pub facing: Vec3,
    pub radius: f32,
    pub personal_space: f32,
    pub height: f32,
    pub party: bool,
    pub owned: bool,
    pub in_combat: bool,
}

/// What the bump does, in its order.
#[derive(Clone, Debug, PartialEq)]
pub enum BumpCall {
    /// CSWSObject::SetPosition(position, a, b, c) on the creature `id`.
    SetPosition { id: u32, position: Vec3, flags: [u32; 3] },
    /// CSWSObject::ClearAllActions(1) on the friend.
    ClearAllActions { id: u32 },
    /// CSWSCreature::AddMoveToPointActionToFront on the friend.
    AddMoveToFront { id: u32, action: MoveAction },
    /// The client party's entry `index` +4 (raw: GetIndex isn't checked) written.
    FollowEntryKind { index: i32, kind: u32 },
}

/// What the bump reads of the game.
pub trait BumpWorld {
    /// The walker (`this`).
    fn walker(&mut self) -> Checked<BumpCreature>;
    /// The friend the caller passes (GetCreatureByGameObjectID: never null at the callers).
    fn friend(&mut self, id: u32) -> Checked<BumpCreature>;

    // reads.

    /// CClientExoApp::GetInGameGui's set.
    fn gui_busy(&mut self) -> Checked<bool>;
    /// CSWParty::GetCharacter(0)'s +4 (its client id); None for no character.
    fn client_first_character(&mut self) -> Checked<Option<u32>>;
    /// CClientExoAppInternal::ServerToClientObjectId.
    fn server_to_client(&mut self, id: u32) -> Checked<u32>;
    /// : set, only the leader's bump applies.
    fn leader_only(&mut self) -> bool {
        true
    }
    /// CSWSObject::GetReputation(walker, friend, 0).
    fn reputation(&mut self, friend: u32) -> Checked<i32>;
    /// GetCreatureByGameObjectID(GetPlayerCreatureId): the creature's id, None for none.
    fn player_creature(&mut self) -> Checked<Option<u32>>;
    /// The kind (the dword at +0) of the node at the head of the friend's queue, None for an empty
    /// queue; and every node's kind as the bump reads it (the word at +0), from the head.
    fn queue_head(&mut self, friend: u32) -> Checked<Option<u32>>;
    fn queue_kinds(&mut self, friend: u32) -> Checked<Vec<u16>>;
    fn round_busy(&mut self, friend: u32) -> Checked<bool>;

    // BumpFriends' reads.

    /// CSWSArea::ComputeSafeLocation(point, reach, the friend's request, 1, out) on the walker's
    /// area (GetArea, as the walker stands now): the place found, None for none.
    fn safe_location(&mut self, point: Vec3, reach: f32, friend: u32) -> Checked<Option<Vec3>>;
    /// == 1 on the
    /// walker's area: no door in the way.
    fn doors_clear(&mut self, from: Vec3, to: Vec3, low: f32, high: f32, radius: f32) -> Checked<bool>;
    /// CSWSArea::ComputeSafeLocationInDirection(from, direction, reach, the friend's request, 1,
    /// out) == 1 on the walker's area: the place, None for none.
    fn safe_location_in_direction(&mut self, from: Vec3, direction: Vec3, reach: f32, friend: u32) -> Checked<Option<Vec3>>;
    /// GetArea on the friend, then its (unchecked: no area crashes the game).
    fn friend_area_id(&mut self, friend: u32) -> Checked<u32>;
    /// CSWParty::GetIndex(ServerToClientObjectId(friend)) on the client party, as it answers.
    fn client_party_index(&mut self, friend: u32) -> Checked<i32>;
    /// Makes `call`.
    fn call(&mut self, call: BumpCall) -> Checked<()>;
}

/// lineproject: `p` projected onto the line through `a` and `b`. The direction `b - a`
/// (each stored), its square `(x² + y²) + z²` with each square stored, the parameter
/// `(v.z d.z + (v.y d.y + v.x d.x)) / square` for `v = p - a` (the numerator stored, the quotient
/// stored; skipped for a square of exactly 0, which stays the parameter), then `a + t d` with each
/// product stored.
pub fn lineproject(a: Vec3, b: Vec3, p: Vec3) -> Vec3 {
    let d = sub(b, a);
    let (xx, yy, zz) = (r(w(d[0]) * w(d[0])), r(w(d[1]) * w(d[1])), r(w(d[2]) * w(d[2])));
    let mut t = r((w(xx) + w(yy)) + w(zz));
    if t != 0.0 {
        let v = sub(p, a);
        let n = r(w(v[2]) * w(d[2]) + (w(v[1]) * w(d[1]) + w(v[0]) * w(d[0])));
        t = r(w(n) / w(t));
    }
    let s = d.map(|c| r(w(t) * w(c)));
    std::array::from_fn(|i| r(w(s[i]) + w(a[i])))
}

/// : whether the walker bumps `friend`.
pub fn can_bump<W: BumpWorld + ?Sized>(world: &mut W, walker: u32, friend: &BumpCreature) -> Checked<bool> {
    if world.gui_busy()? {
        return Ok(false);
    }
    let Some(first) = world.client_first_character()? else { return Ok(false) };
    if world.server_to_client(walker)? == first && (friend.party || friend.owned) {
        return Ok(true);
    }
    if world.leader_only() {
        return Ok(false);
    }
    if !(world.reputation(friend.id)? >= FRIENDLY && !friend.party) {
        return Ok(false);
    }
    let pc = world.player_creature()?;
    let is_walker = pc == Some(walker);
    let is_friend = pc == Some(friend.id);
    if !is_walker && is_friend {
        return Ok(false);
    }
    if is_walker && !is_friend {
        let mut answer = friend.party;
        if let Some(kind) = world.queue_head(friend.id)?
            && BUSY_KINDS.contains(&kind)
        {
            answer = false;
        }
        return Ok(answer);
    }
    if !is_walker && !is_friend {
        return Ok(world.queue_head(friend.id)?.is_none() && !friend.in_combat && !world.round_busy(friend.id)?);
    }
    Ok(false)
}

/// CSWSCreature::BumpFriends(friend, a, b) on the walker: 1 when the friend was moved or given a
/// move.
pub fn bump_friends<W: BumpWorld + ?Sized>(world: &mut W, friend_id: u32, a: Vec3, b: Vec3) -> Checked<bool> {
    let me = world.walker()?;
    let friend = world.friend(friend_id)?;
    if !can_bump(world, me.id, &friend)? {
        return Ok(false);
    }
    let at = friend.position;
    let step = r(w(r(w(friend.personal_space) + SLACK)) + w(me.personal_space));
    let projected = lineproject(a, b, at);
    let way = normalize(sub(at, projected));
    let off = way.map(|c| r(w(step) * w(c)));
    let mut target: Vec3 = std::array::from_fn(|i| r(w(projected[i]) + w(off[i])));
    let saved = me.position;
    world.call(BumpCall::SetPosition { id: me.id, position: projected, flags: [1, 0, 0] })?;
    // An opaque flag, so the release build can't make the choice a `minss` (which would pick by
    // its own rule between -0 and +0).
    let friends = std::hint::black_box(!(at[2] > target[2]));
    let base = if friends { at[2] } else { target[2] };
    let (low, high) = (r(w(base) - SLACK), r(w(base) + w(friend.height)));
    let safe = world.safe_location(target, SAFE_REACH, friend.id)?;
    if let Some(p) = safe {
        target = p;
    }
    // The radius goes through the FPU (fld, fstp), as do the facing's components.
    let clear = world.doors_clear(at, target, low, high, crate::walk::quiet(friend.radius))?;
    let put_back = BumpCall::SetPosition { id: me.id, position: saved, flags: [1, 1, 0] };
    if safe.is_some() && clear {
        let moving = world.queue_kinds(friend.id)?.iter().any(|&k| k == 1 || k == 0x11);
        if !moving {
            world.call(BumpCall::ClearAllActions { id: friend.id })?;
            let area = world.friend_area_id(friend.id)?;
            let action = MoveAction {
                group: 0xffff,
                goal: target,
                area,
                target: INVALID,
                run: 1,
                range: 0.0,
                timeout: 0.0,
                client_path: 0,
                client_id: 0,
                formation: 0,
                bits_7: 0,
                shorten: 0,
                bit_9: 0,
                offset: [0.0; 3],
                deadline: (0, 0),
                bit_10: 0,
            };
            world.call(BumpCall::AddMoveToFront { id: friend.id, action })?;
        }
        world.call(put_back)?;
        return Ok(true);
    }
    let away = me.facing.map(|c| -crate::walk::quiet(c));
    if let Some(p) = world.safe_location_in_direction(b, away, SIDE_REACH, friend.id)? {
        world.call(BumpCall::SetPosition { id: friend.id, position: p, flags: [1, 1, 0] })?;
        if friend.party {
            let index = world.client_party_index(friend.id)?;
            world.call(BumpCall::FollowEntryKind { index, kind: 0 })?;
        }
        world.call(put_back)?;
        return Ok(true);
    }
    world.call(put_back)?;
    Ok(false)
}

/// A world with no client: finds no party character, so nobody is bumped.
pub struct NoBump;

impl BumpWorld for NoBump {
    fn walker(&mut self) -> Checked<BumpCreature> {
        Ok(BumpCreature::default())
    }
    fn friend(&mut self, id: u32) -> Checked<BumpCreature> {
        Ok(BumpCreature { id, ..BumpCreature::default() })
    }
    fn gui_busy(&mut self) -> Checked<bool> {
        Ok(false)
    }
    fn client_first_character(&mut self) -> Checked<Option<u32>> {
        Ok(None)
    }
    fn server_to_client(&mut self, id: u32) -> Checked<u32> {
        Ok(id)
    }
    fn reputation(&mut self, _: u32) -> Checked<i32> {
        Ok(0)
    }
    fn player_creature(&mut self) -> Checked<Option<u32>> {
        Ok(None)
    }
    fn queue_head(&mut self, _: u32) -> Checked<Option<u32>> {
        Ok(None)
    }
    fn queue_kinds(&mut self, _: u32) -> Checked<Vec<u16>> {
        Ok(Vec::new())
    }
    fn round_busy(&mut self, _: u32) -> Checked<bool> {
        Ok(false)
    }
    fn safe_location(&mut self, _: Vec3, _: f32, _: u32) -> Checked<Option<Vec3>> {
        Err(Bad)
    }
    fn doors_clear(&mut self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32) -> Checked<bool> {
        Err(Bad)
    }
    fn safe_location_in_direction(&mut self, _: Vec3, _: Vec3, _: f32, _: u32) -> Checked<Option<Vec3>> {
        Err(Bad)
    }
    fn friend_area_id(&mut self, _: u32) -> Checked<u32> {
        Err(Bad)
    }
    fn client_party_index(&mut self, _: u32) -> Checked<i32> {
        Err(Bad)
    }
    fn call(&mut self, _: BumpCall) -> Checked<()> {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminatedPath {
    pub words: [u32; 4],
    pub byte_60: u8,
}

/// What TerminateClientSidePath writes for `path` (its byte argument).
pub fn terminated_path(path: u32) -> TerminatedPath {
    TerminatedPath { words: [0.0f32.to_bits(), 0.0f32.to_bits(), 0.0f32.to_bits(), 0xffff], byte_60: path.wrapping_sub(1) as u8 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lineproject_follows_the_game() {
        assert_eq!(lineproject([0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [3.0, 4.0, 5.0]), [3.0, 0.0, 0.0]);
        // A line of no length: the parameter is the square (0), the point a.
        assert_eq!(lineproject([1.0, 2.0, 3.0], [1.0, 2.0, 3.0], [9.0, 9.0, 9.0]), [1.0, 2.0, 3.0]);
        // Rounded squares: a square stored before the sum.
        let a = [0.1f32, 0.2, 0.3];
        let b = [1.7f32, -2.3, 0.9];
        let p = [0.4f32, 0.5, 0.6];
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let sq = (((d[0] as f64 * d[0] as f64) as f32 as f64 + (d[1] as f64 * d[1] as f64) as f32 as f64) + (d[2] as f64 * d[2] as f64) as f32 as f64) as f32;
        let v = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
        let n = (v[2] as f64 * d[2] as f64 + (v[1] as f64 * d[1] as f64 + v[0] as f64 * d[0] as f64)) as f32;
        let t = (n as f64 / sq as f64) as f32;
        let want: Vec3 = std::array::from_fn(|i| ((t as f64 * d[i] as f64) as f32 as f64 + a[i] as f64) as f32);
        assert_eq!(lineproject(a, b, p).map(f32::to_bits), want.map(f32::to_bits));
    }

    /// A world that answers the bump's reads from fields and notes its calls.
    struct Scene {
        walker: BumpCreature,
        friend: BumpCreature,
        first: Option<u32>,
        leader_only: bool,
        safe: Option<Vec3>,
        clear: bool,
        side: Option<Vec3>,
        kinds: Vec<u16>,
        calls: Vec<BumpCall>,
        asked: Vec<(Vec3, f32, f32)>,
    }

    impl BumpWorld for Scene {
        fn walker(&mut self) -> Checked<BumpCreature> {
            Ok(self.walker)
        }
        fn friend(&mut self, _: u32) -> Checked<BumpCreature> {
            Ok(self.friend)
        }
        fn gui_busy(&mut self) -> Checked<bool> {
            Ok(false)
        }
        fn client_first_character(&mut self) -> Checked<Option<u32>> {
            Ok(self.first)
        }
        fn server_to_client(&mut self, id: u32) -> Checked<u32> {
            Ok(id + 0x1000)
        }
        fn leader_only(&mut self) -> bool {
            self.leader_only
        }
        fn reputation(&mut self, _: u32) -> Checked<i32> {
            Ok(50)
        }
        fn player_creature(&mut self) -> Checked<Option<u32>> {
            Ok(Some(0x999))
        }
        fn queue_head(&mut self, _: u32) -> Checked<Option<u32>> {
            Ok(self.kinds.first().map(|&k| k as u32))
        }
        fn queue_kinds(&mut self, _: u32) -> Checked<Vec<u16>> {
            Ok(self.kinds.clone())
        }
        fn round_busy(&mut self, _: u32) -> Checked<bool> {
            Ok(false)
        }
        fn safe_location(&mut self, point: Vec3, _: f32, _: u32) -> Checked<Option<Vec3>> {
            self.asked.push((point, 0.0, 0.0));
            Ok(self.safe)
        }
        fn doors_clear(&mut self, _: Vec3, _: Vec3, low: f32, high: f32, _: f32) -> Checked<bool> {
            self.asked.push(([0.0; 3], low, high));
            Ok(self.clear)
        }
        fn safe_location_in_direction(&mut self, _: Vec3, _: Vec3, _: f32, _: u32) -> Checked<Option<Vec3>> {
            Ok(self.side)
        }
        fn friend_area_id(&mut self, _: u32) -> Checked<u32> {
            Ok(0x44)
        }
        fn client_party_index(&mut self, _: u32) -> Checked<i32> {
            Ok(2)
        }
        fn call(&mut self, call: BumpCall) -> Checked<()> {
            self.calls.push(call);
            Ok(())
        }
    }

    fn scene() -> Scene {
        Scene {
            walker: BumpCreature { id: 1, position: [0.0, 0.0, 0.0], facing: [1.0, 0.0, 0.0], personal_space: 0.4, radius: 0.3, height: 2.0, ..BumpCreature::default() },
            friend: BumpCreature { id: 2, position: [5.0, 1.0, 0.0], personal_space: 0.5, radius: 0.3, height: 1.8, party: true, ..BumpCreature::default() },
            first: Some(0x1001),
            leader_only: true,
            safe: Some([5.0, 2.0, 0.0]),
            clear: true,
            side: None,
            kinds: vec![],
            calls: vec![],
            asked: vec![],
        }
    }

    #[test]
    fn the_leader_bumps_a_party_member_aside() {
        let mut s = scene();
        assert_eq!(bump_friends(&mut s, 2, [0.0, 0.0, 0.0], [10.0, 0.0, 0.0]), Ok(true));
        // The walker stands on the line where the friend projects, then goes back.
        assert_eq!(s.calls[0], BumpCall::SetPosition { id: 1, position: [5.0, 0.0, 0.0], flags: [1, 0, 0] });
        // The target: (5, 0, 0) + (0, 1, 0) * ((0.5 + 0.1) + 0.4) = (5, 1, 0) ... as floats.
        let step = ((0.5f32 as f64 + SLACK) as f32 as f64 + 0.4f32 as f64) as f32;
        assert_eq!(s.asked[0].0, [5.0, step, 0.0]);
        // Heights from the lower z (both 0 here: the friend's).
        assert_eq!((s.asked[1].1, s.asked[1].2), ((0.0 - SLACK) as f32, 1.8));
        // A friend above the target: the target's z.
        let mut high = scene();
        high.friend.position[2] = 0.5;
        bump_friends(&mut high, 2, [0.0, 0.0, 0.0], [10.0, 0.0, 0.0]).unwrap();
        let z = high.asked[0].0[2];
        assert!(z < 0.5);
        assert_eq!(high.asked[1].1, (z as f64 - SLACK) as f32);
        assert_eq!(s.calls[1], BumpCall::ClearAllActions { id: 2 });
        let BumpCall::AddMoveToFront { id: 2, action } = &s.calls[2] else { panic!("{:?}", s.calls) };
        assert_eq!((action.goal, action.area, action.run, action.group), ([5.0, 2.0, 0.0], 0x44, 1, 0xffff));
        assert_eq!(s.calls[3], BumpCall::SetPosition { id: 1, position: [0.0, 0.0, 0.0], flags: [1, 1, 0] });
    }

    #[test]
    fn a_friend_already_moving_keeps_its_queue() {
        let mut s = scene();
        s.kinds = vec![0x30, 0x11];
        assert_eq!(bump_friends(&mut s, 2, [0.0; 3], [10.0, 0.0, 0.0]), Ok(true));
        assert_eq!(s.calls.len(), 2);
    }

    #[test]
    fn no_safe_spot_tries_the_side_then_gives_up() {
        let mut s = scene();
        s.clear = false;
        s.side = Some([4.0, -3.0, 0.0]);
        assert_eq!(bump_friends(&mut s, 2, [0.0; 3], [10.0, 0.0, 0.0]), Ok(true));
        assert_eq!(s.calls[1], BumpCall::SetPosition { id: 2, position: [4.0, -3.0, 0.0], flags: [1, 1, 0] });
        assert_eq!(s.calls[2], BumpCall::FollowEntryKind { index: 2, kind: 0 });
        let mut s = scene();
        s.safe = None;
        assert_eq!(bump_friends(&mut s, 2, [0.0; 3], [10.0, 0.0, 0.0]), Ok(false));
        assert_eq!(s.calls.len(), 2);
    }

    #[test]
    fn only_the_leader_bumps_with_the_shipped_switch() {
        let mut s = scene();
        s.first = Some(0x7777);
        assert_eq!(bump_friends(&mut s, 2, [0.0; 3], [10.0, 0.0, 0.0]), Ok(false));
        assert!(s.calls.is_empty());
        // A stranger to the party is bumped by the leader only with an owner.
        let mut s = scene();
        s.friend.party = false;
        assert_eq!(bump_friends(&mut s, 2, [0.0; 3], [10.0, 0.0, 0.0]), Ok(false));
        s.friend.owned = true;
        assert_eq!(bump_friends(&mut s, 2, [0.0; 3], [10.0, 0.0, 0.0]), Ok(true));
        // With the switch clear, an idle friendly stranger is bumped by anyone but the player.
        let mut s = scene();
        s.first = Some(0x7777);
        s.leader_only = false;
        s.friend.party = false;
        assert_eq!(bump_friends(&mut s, 2, [0.0; 3], [10.0, 0.0, 0.0]), Ok(true));
        s.kinds = vec![0x1e];
        s.calls.clear();
        assert_eq!(bump_friends(&mut s, 2, [0.0; 3], [10.0, 0.0, 0.0]), Ok(false));
    }

    #[test]
    fn the_terminated_path_drops_the_client_path() {
        assert_eq!(terminated_path(3), TerminatedPath { words: [0, 0, 0, 0xffff], byte_60: 2 });
        assert_eq!(terminated_path(0).byte_60, 0xff);
        assert_eq!(terminated_path(0x101).byte_60, 0);
    }
}
