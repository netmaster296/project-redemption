//! Quirks reproduced as the engine has them:
//! - AIActionCheckInterAreaPathfinding fills the request's list from shifted by one
//! not from.
//! - AIActionCheckMoveAwayFromObject walks the queue again from its head after every
//! CancelAction: a node of kind 3 for the target that CancelAction leaves (its ClearAction
//! answers other than 1) makes the game loop for ever; the standalone flow declines after `CANCEL_LIMIT`.

use tsl_walkmesh::Vec3;

use crate::interact::{Checked, Decline, MoveToPoint, Param};

/// The handlers' answers.
pub const IN_PROGRESS: u32 = 1;
pub const COMPLETE: u32 = 2;
pub const FAILED: u32 = 3;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// The action kinds these handlers run and queue.
pub mod kind {
    pub const MOVE_TO_POINT: u32 = 0x01;
    pub const CHECK_MOVE_TO_OBJECT: u32 = 0x02;
    pub const CHECK_MOVE_AWAY_FROM_OBJECT: u32 = 0x03;
    pub const CHECK_INTER_AREA_PATHFINDING: u32 = 0x04;
    pub const CHECK_MOVE_TO_POINT: u32 = 0x0a;
    pub const CHECK_MOVE_TO_OBJECT_RADIUS: u32 = 0x11;
    pub const CHECK_MOVE_TO_POINT_RADIUS: u32 = 0x12;
    pub const CHANGE_FACING_OBJECT: u32 = 0x13;
    pub const WAIT: u32 = 0x1e;
    pub const CHECK_MOVE_AWAY_FROM_LOCATION: u32 = 0x2c;
    pub const CHANGE_FACING_POINT: u32 = 0x31;
    pub const FOLLOW_LEADER: u32 = 0x3d;
    pub const CHECK_MOVE_TO_FOLLOW_RADIUS: u32 = 0x40;
    pub const FOLLOW_OWNER: u32 = 0x46;
}

/// The type of an area game object: ChangeFacingObject wants a type above.
pub const AREA_TYPE: u8 = 4;
/// The squared length below which a facing is left alone.
pub const FACING_MIN: f64 = 1e-5f32 as f64;
/// What the radius checks add to their range.
pub const RANGE_SLACK: f64 = 0.01f32 as f64;
/// CheckInterAreaPathfinding: the goal's x moved back by 5 and the
/// wait it queues.
pub const INTER_AREA_STEP: f64 = 5.0;
pub const INTER_AREA_WAIT: f32 = 0.75;
/// The follow-entry kind CheckMoveToFollowRadius sets (the follower runs back to its point).
pub const FOLLOW_KIND_RUN_BACK: u32 = 5;
/// The group AddAction / AddMoveToPointAction get from the follow-owner action (a new group).
pub const GROUP_NEW: u16 = 0xffff;
/// How many times the move-away check cancels before the lift declines (the game would loop).
pub const CANCEL_LIMIT: usize = 4096;
/// Maximum re-queue attempts for move-check retries before breaking out of an unreachable loop.
pub const MOVE_RETRY_CAP: u32 = 32;

/// The request words the inter-area check reads and writes (CPathfindInformation).
pub mod request {
    /// +4: the creature's radius (CheckMoveToPoint doubles it).
    pub const RADIUS: usize = 0x04;
    pub const GOAL: usize = 0x5c;
    pub const GOAL_AREA: usize = 0x70;
    /// : set when the check queues the move to the next area.
    pub const NEXT_AREA: usize = 0xa4;
    pub const LEGS: usize = 0xa8;
}

/// The action node as the handlers read it: its group and its parameter words from
/// as memcpy reads them whatever the count says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CheckNode {
    pub group: u16,
    pub words: [u32; 13],
}

impl CheckNode {
    pub fn word(&self, i: usize) -> u32 {
        self.words[i]
    }

    pub fn float(&self, i: usize) -> f32 {
        f32::from_bits(self.words[i])
    }

    fn point(&self) -> Vec3 {
        [self.float(0), self.float(1), self.float(2)]
    }
}

/// GetObjectArray's CGameObjectArray::GetGameObject as the handlers look: None when the lookup
/// fails; else the pointer it gave, null or not, its
/// type byte (+8, read only from a non-null one) and whether its AsSWSObject and
/// AsSWSCreature answer non-null.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GameObject {
    pub null: bool,
    pub kind: u8,
    pub as_object: bool,
    pub as_creature: bool,
}

/// One node of the creature's queue as the move-away check reads it: its kind (the dword
/// at +0), its first parameter word and its group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueuedNode {
    pub kind: u32,
    pub word0: u32,
    pub group: u16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Owner {
    pub id: u32,
    pub position: Vec3,
    /// GetArea on the owner.
    pub area: u32,
}

/// What the handlers do to the game, in their order.
#[derive(Clone, Debug, PartialEq)]
pub enum MoveCall {
    /// CSWSObject::AddActionToFront(kind, group, params) on the creature.
    AddActionToFront { kind: u32, group: u16, params: Vec<Param> },
    /// CSWSObject::AddAction(kind, group, params): to the back.
    AddAction { kind: u32, group: u16, params: Vec<Param> },
    /// CSWSCreature::AddMoveToPointActionToFront and AddMoveToPointAction (to the back).
    AddMoveToFront(MoveToPoint),
    AddMove(MoveToPoint),
    /// CSWSCreature::AddPathfindingWaitActionToFront(group, seconds).
    AddPathfindingWait { group: u16, seconds: f32 },
    /// CSWSObject::SetOrientation(facing).
    SetOrientation(Vec3),
    /// CSWSCreature::SetLockOrientationToObject(target, flag).
    SetLockOrientation { target: u32, flag: u32 },
    /// CSWSCreature::CancelAction(0, group).
    CancelAction { group: u16 },
    /// CPathfindInformation::ResetInterAreaSearchData on the request.
    ResetInterAreaSearch,
    /// The request's inter-area lists replaced: and freed where set, the new blocks
    /// (allocator, `(count - 1) * 4` and, past two legs, `(count - 2) * 4` bytes) put in
    /// written.
    InterAreaLists { ac: Vec<u32>, b0: Option<Vec<u32>>, count: u32 },
    /// CSWSModule::SetIntraAreaGoal(request) on the server's module.
    SetIntraAreaGoal,
    /// A word of the request written.
    RequestWord { offset: usize, value: u32 },
    /// (the movement state) written.
    MovementState(u32),
    /// The client party's entry `index` +4 (how the follower gets back) written.
    FollowEntryKind { index: usize, kind: u32 },
}

/// What the handlers read of the game, in its terms.
pub trait MoveCheckWorld {
    /// The creature's id (+4).
    fn id(&self) -> u32;
    /// The virtual GetDead: its answer.
    fn dead(&mut self) -> Checked<u32>;
    /// : in the player's party.
    fn party_member(&mut self) -> Checked<bool>;
    /// GetCurrentHitPoints(0) (the virtual at 0x9c), the short it answers.
    fn current_hit_points(&mut self) -> Checked<i16>;
    /// (the follow-leader action tests it), (the creature has an owner) and
    /// (the movement flags; bit 1: it may move).
    fn word_500(&mut self) -> Checked<u32>;
    fn has_owner(&mut self) -> Checked<bool>;
    fn movement_flags(&mut self) -> Checked<u16>;
    /// non-null.
    fn has_request(&mut self) -> Checked<bool>;
    /// A word of the request.
    fn request_word(&mut self, offset: usize) -> Checked<u32>;
    /// The request's list's entry `i` (its block, read where the engine reads it).
    fn inter_area_entry(&mut self, i: usize) -> Checked<u32>;
    /// : where the creature stands.
    fn position(&mut self) -> Checked<Vec3>;
    /// CSWSObject::GetArea on the creature: the area's handle, 0 for none.
    fn area(&mut self) -> Checked<u32>;
    /// The area's object id.
    fn area_object_id(&mut self, area: u32) -> Checked<u32>;
    /// GetGameObject(id) (see `GameObject`).
    fn game_object(&mut self, id: u32) -> Checked<Option<GameObject>>;
    /// GetArea on the game object `id` (`cast`: on its AsSWSObject).
    fn object_area(&mut self, id: u32, cast: bool) -> Checked<u32>;
    /// The game object's (`cast`: its AsSWSObject's).
    fn object_position(&mut self, id: u32, cast: bool) -> Checked<Vec3>;
    /// The game object's AsSWSCreature's : where it was bound for another area.
    fn creature_bound_at(&mut self, id: u32) -> Checked<Vec3>;
    /// CServerExoApp::GetModule -> CSWSModule::GetArea (no argument): its area's handle.
    fn module_area(&mut self) -> Checked<u32>;
    /// CSWSCreature::GetUseRange(target, &point, &range, 0, 0) with the point at (0, 0, 0): the
    /// point and range it leaves (it always writes the range).
    fn use_range(&mut self, target: u32) -> Checked<(Vec3, f32)>;
    /// CSWSCreature::GetIsInUseRange(target, extra, list mode, flag).
    fn in_use_range(&mut self, target: u32, extra: f32, list_mode: u32, flag: u32) -> Checked<bool>;
    /// on the area: the point the
    /// creature moves away to.
    fn point_away(&mut self, area: u32, from: Vec3, of: Vec3, distance: f32) -> Checked<Vec3>;
    /// The creature's queue from its head, as it stands now.
    fn queue(&mut self) -> Checked<Vec<QueuedNode>>;
    /// CSWParty::GetIndex(ServerToClientObjectId(the creature's id)) on the client's party: None
    /// for -1.
    fn client_party_index(&mut self) -> Checked<Option<usize>>;
    /// ClientToServerObjectId of the client party's first entry: the leader's server id.
    fn client_leader(&mut self) -> Checked<u32>;
    /// The party table (GetPartyTable; None without one) and the creature it says owns this one.
    fn owner(&mut self) -> Checked<Option<Owner>>;
    /// The dword at `address` (AIActionCheckMoveToPoint's AddActionToFront reads one).
    fn memory_word(&mut self, address: u32) -> Checked<u32>;
    /// Makes `call`.
    fn call(&mut self, call: MoveCall) -> Checked<()>;
    /// A handler is about to answer 3 at the instruction `address` because of `test`: tsl-sim logs
    /// it (as `InteractWorld::refused`); the game's own world logs nothing.
    fn refused(&mut self, _address: u32, _test: &'static str) {}
}

/// A handler's answer 3 at the game's exit `address`, its `test` logged (`MoveCheckWorld::refused`).
fn fail<W: MoveCheckWorld + ?Sized>(world: &mut W, address: u32, test: &'static str) -> Checked<u32> {
    world.refused(address, test);
    Ok(FAILED)
}

pub fn quiet(x: f32) -> f32 {
    if x.is_nan() { f32::from_bits(x.to_bits() | 0x0040_0000) } else { x }
}

#[inline]
fn w(x: f32) -> f64 {
    x as f64
}

#[inline]
fn r(x: f64) -> f32 {
    x as f32
}

/// Vector::operator-=: `a - b`, each stored.
fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| r(w(a[i]) - w(b[i])))
}

/// dotProd: `(x x' + y y') + z z'`, stored.
fn dot(a: Vec3, b: Vec3) -> f32 {
    r(w(a[0]) * w(b[0]) + w(a[1]) * w(b[1]) + w(a[2]) * w(b[2]))
}

/// vector_magnitude: `z z + (y y + x x)` stored, the CRT's sqrt of it stored.
fn magnitude(v: Vec3) -> f32 {
    let (x, y, z) = (w(v[0]), w(v[1]), w(v[2]));
    r(w(r(z * z + (y * y + x * x))).sqrt())
}

/// normalize: `v` over its magnitude ((1, 0, 0) below 1e-9), each `s * c` stored.
fn normalize(v: Vec3) -> Vec3 {
    let length = magnitude(v);
    if w(length) < 1e-9 {
        return [1.0, 0.0, 0.0];
    }
    let s = r(1.0 / w(length));
    v.map(|c| r(w(s) * w(c)))
}

/// The preamble most handlers share: GetDead answering 1, or a party member at 0 hit points or
/// below (`movsx; test; setle`), fails.
fn dead_or_dying<W: MoveCheckWorld + ?Sized>(world: &mut W) -> Checked<bool> {
    if world.dead()? == 1 {
        return Ok(true);
    }
    Ok(world.party_member()? && world.current_hit_points()? <= 0)
}

/// ` & 2 == 2`: the creature may move.
fn mobile<W: MoveCheckWorld + ?Sized>(world: &mut W) -> Checked<bool> {
    Ok(world.movement_flags()? & 2 == 2)
}

/// The move every check queues again, in the node's group, with `range`, `run`, `shorten`, `bit_9`
/// and `bit_10` as each passes them, the rest 0.
#[allow(clippy::too_many_arguments)]
fn move_again(group: u16, point: Vec3, area: u32, target: u32, run: u32, range: f32, shorten: u32, bit_9: u32, bit_10: u32) -> MoveToPoint {
    MoveToPoint {
        group,
        point,
        area,
        target,
        run,
        range,
        timeout: 0.0,
        client_path: 0,
        client_path_id: 0,
        formation: 0,
        bits_7: 0,
        shorten,
        bit_9,
        offset: [0.0; 2],
        timer: (0, 0),
        bit_10,
    }
}

/// The facing both facing handlers set: `d` with z 0, left alone when its square is below 1e-5
/// (or NaN: `fcomp; test ah, 1; jne`), else normalized.
fn face<W: MoveCheckWorld + ?Sized>(world: &mut W, d: Vec3) -> Checked<()> {
    let d = [d[0], d[1], 0.0];
    if w(dot(d, d)) >= FACING_MIN {
        world.call(MoveCall::SetOrientation(normalize(d)))?;
    }
    Ok(())
}

/// AIActionChangeFacingObject: the target (word 0) must be a game object
/// of a type above an area's, in the creature's area (GetArea compared, both none included); the
/// creature turns to it (its AsSWSObject's position). 2, or 3.
pub fn change_facing_object<W: MoveCheckWorld + ?Sized>(world: &mut W, node: &CheckNode) -> Checked<u32> {
    if dead_or_dying(world)? {
        return fail(world, 0x5bb321, "AIActionChangeFacingObject: the creature is dead (GetDead) or a party member at 0 hit points or below (GetCurrentHitPoints(0))");
    }
    let target = node.word(0);
    let Some(object) = world.game_object(target)? else { return fail(world, 0x5bb3fe, "AIActionChangeFacingObject: the target is not a game object (GetGameObject)") };
    if object.null {
        return Err(Decline);
    }
    if object.kind <= AREA_TYPE {
        return fail(world, 0x5bb3f5, "AIActionChangeFacingObject: the target is an area or a type below it");
    }
    let theirs = world.object_area(target, false)?;
    if theirs != world.area()? {
        return fail(world, 0x5bb3c0, "AIActionChangeFacingObject: the target is not in the creature's area (GetArea)");
    }
    // Its AsSWSObject's, read unchecked: an object with none crashes the game.
    if !object.as_object {
        return Err(Decline);
    }
    let at = world.object_position(target, true)?;
    let me = world.position()?;
    face(world, sub(at, me))?;
    Ok(COMPLETE)
}

/// AIActionChangeFacingPoint: the creature turns to the point (words 0-2).
pub fn change_facing_point<W: MoveCheckWorld + ?Sized>(world: &mut W, node: &CheckNode) -> Checked<u32> {
    if dead_or_dying(world)? {
        return fail(world, 0x5bb4d1, "AIActionChangeFacingPoint: the creature is dead (GetDead) or a party member at 0 hit points or below (GetCurrentHitPoints(0))");
    }
    let me = world.position()?;
    face(world, sub(node.point(), me))?;
    Ok(COMPLETE)
}

/// The move away from `of` both move-away checks queue when the creature is within `distance`
/// (`dot(d, d) <= distance²`, NaN not): point on the area, the check again, the
/// move (shortened, no target) and a pathfinding wait.
#[allow(clippy::too_many_arguments)]
fn move_away<W: MoveCheckWorld + ?Sized>(world: &mut W, group: u16, area: u32, of: Vec3, distance: f32, run: u32, again: (u32, Vec<Param>)) -> Checked<()> {
    let me = world.position()?;
    let point = world.point_away(area, me, of, quiet(distance))?;
    let area_id = world.area_object_id(area)?;
    world.call(MoveCall::AddActionToFront { kind: again.0, group, params: again.1 })?;
    world.call(MoveCall::AddMoveToFront(move_again(group, point, area_id, INVALID, run, 0.0, 1, 0, 0)))?;
    world.call(MoveCall::AddPathfindingWait { group, seconds: 0.0 })
}

/// `dot(d, d) <= distance * distance` as `fld d2; fcompp; test ah, 1; jne` takes it.
fn within(d: Vec3, distance: f32) -> bool {
    let d2 = r(w(distance) * w(distance));
    dot(d, d) <= d2
}

/// AIActionCheckMoveAwayFromObject: the object (word 0), run (1), the
/// distance (2) and the tries left (3). The object must be a game object. Every other move-away
/// check for it in the queue is cancelled (CancelAction on its group, the walk starting again at
/// the head), then, in the object's area, within the distance and with a try left, the check
/// again with one try fewer, a move to point and a wait. 2.
pub fn check_move_away_from_object<W: MoveCheckWorld + ?Sized>(world: &mut W, node: &CheckNode) -> Checked<u32> {
    if dead_or_dying(world)? {
        return fail(world, 0x5bb616, "AIActionCheckMoveAwayFromObject: the creature is dead (GetDead) or a party member at 0 hit points or below (GetCurrentHitPoints(0))");
    }
    let (target, run, distance, tries) = (node.word(0), node.word(1), node.float(2), node.word(3) as i32);
    let Some(object) = world.game_object(target)? else { return fail(world, 0x5bb6df, "AIActionCheckMoveAwayFromObject: the object is not a game object (GetGameObject)") };
    // Its read through the pointer GetGameObject gave, unchecked.
    if object.null {
        return Err(Decline);
    }
    let at = world.object_position(target, false)?;
    let area = world.object_area(target, false)?;
    let mut cancels = 0;
    'again: loop {
        for n in world.queue()? {
            if n.kind == kind::CHECK_MOVE_AWAY_FROM_OBJECT && n.word0 == target {
                world.call(MoveCall::CancelAction { group: n.group })?;
                cancels += 1;
                if cancels > CANCEL_LIMIT {
                    return Err(Decline);
                }
                continue 'again;
            }
        }
        break;
    }
    let me = world.position()?;
    let d = sub(me, at);
    if area == world.area()? && within(d, distance) && tries >= 1 {
        let left = tries - 1;
        let params = vec![Param::Object(target), Param::Int(run as i32), Param::Float(distance), Param::Int(left)];
        move_away(world, node.group, area, at, distance, run, (kind::CHECK_MOVE_AWAY_FROM_OBJECT, params))?;
    }
    Ok(COMPLETE)
}

/// AIActionCheckMoveAwayFromLocation: the point (words 0-2), run (3), the
/// distance (4) and a word passed back as is (5). Within the distance: the check again, a move to
/// point on the creature's area (read unchecked: no area crashes the game, the standalone flow
/// declines) and a wait. 2.
pub fn check_move_away_from_location<W: MoveCheckWorld + ?Sized>(world: &mut W, node: &CheckNode) -> Checked<u32> {
    if dead_or_dying(world)? {
        return fail(world, 0x5bb981, "AIActionCheckMoveAwayFromLocation: the creature is dead (GetDead) or a party member at 0 hit points or below (GetCurrentHitPoints(0))");
    }
    let area = world.area()?;
    let (point, run, distance, extra) = (node.point(), node.word(3), node.float(4), node.word(5));
    let me = world.position()?;
    if within(sub(me, point), distance) {
        if area == 0 {
            return Err(Decline);
        }
        let params = vec![
            Param::Float(point[0]),
            Param::Float(point[1]),
            Param::Float(point[2]),
            Param::Int(run as i32),
            Param::Float(distance),
            Param::Int(extra as i32),
        ];
        move_away(world, node.group, area, point, distance, run, (kind::CHECK_MOVE_AWAY_FROM_LOCATION, params))?;
    }
    Ok(COMPLETE)
}

pub fn check_inter_area_pathfinding<W: MoveCheckWorld + ?Sized>(world: &mut W, node: &CheckNode) -> Checked<u32> {
    if dead_or_dying(world)? {
        return fail(world, 0x5bbbd2, "AIActionCheckInterAreaPathfinding: the creature is dead (GetDead) or a party member at 0 hit points or below (GetCurrentHitPoints(0))");
    }
    if world.area()? == 0 {
        return Ok(IN_PROGRESS);
    }
    let count = world.request_word(request::LEGS)? as i32;
    if count < 2 {
        world.call(MoveCall::ResetInterAreaSearch)?;
    } else {
        let ac: Vec<u32> = (0..(count - 1) as usize).map(|i| world.inter_area_entry(i + 1)).collect::<Checked<_>>()?;
        let b0 = if count > 2 { Some(ac[..(count - 2) as usize].to_vec()) } else { None };
        world.call(MoveCall::InterAreaLists { ac, b0, count: (count - 1) as u32 })?;
        if world.area()? != 0 {
            world.call(MoveCall::SetIntraAreaGoal)?;
            let goal = [
                quiet(f32::from_bits(world.request_word(request::GOAL)?)),
                quiet(f32::from_bits(world.request_word(request::GOAL + 4)?)),
                quiet(f32::from_bits(world.request_word(request::GOAL + 8)?)),
            ];
            let goal_area = world.request_word(request::GOAL_AREA)?;
            world.call(MoveCall::RequestWord { offset: request::GOAL, value: r(w(goal[0]) - INTER_AREA_STEP).to_bits() })?;
            world.call(MoveCall::RequestWord { offset: request::NEXT_AREA, value: 1 })?;
            world.call(MoveCall::AddMoveToFront(move_again(node.group, goal, goal_area, INVALID, 0, 0.0, 0, 0, 0)))?;
            world.call(MoveCall::AddPathfindingWait { group: node.group, seconds: 0.0 })?;
        }
    }
    world.call(MoveCall::AddActionToFront { kind: kind::WAIT, group: node.group, params: vec![Param::Float(INTER_AREA_WAIT)] })?;
    Ok(COMPLETE)
}

/// (action 2, after a move to an object): the object (word 0) and run (1). The object
/// must be a game object; its use point and range (GetUseRange); its area, or for a creature in
/// none the module's area and where the creature was bound; none fails. In another area
/// than the creature's, or not in use range: the check again, a move to the use point for the
/// object within the use range, a wait. Then SetLockOrientationToObject(OBJECT_INVALID, 0). 2.
pub fn check_move_to_object<W: MoveCheckWorld + ?Sized>(world: &mut W, node: &CheckNode) -> Checked<u32> {
    if dead_or_dying(world)? {
        return fail(world, 0x5bbfa1, "the move-to-object check: the creature is dead (GetDead) or a party member at 0 hit points or below (GetCurrentHitPoints(0))");
    }
    let (target, run) = (node.word(0), node.word(1));
    let Some(object) = world.game_object(target)? else { return fail(world, 0x5bc01e, "the move-to-object check: the object is not a game object (GetGameObject)") };
    // GetArea on the pointer GetGameObject gave, unchecked: a null one crashes the game.
    if object.null {
        return Err(Decline);
    }
    let mut area = world.object_area(target, false)?;
    let (mut point, range) = world.use_range(target)?;
    if area == 0 && object.as_creature {
        area = world.module_area()?;
        point = world.creature_bound_at(target)?;
    }
    if area == 0 {
        return fail(world, 0x5bc0b4, "the move-to-object check: the object is in no area (and is not a creature bound to the module's area)");
    }
    let elsewhere = area != world.area()?;
    if elsewhere || !world.in_use_range(target, 0.0, 0, 0)? {
        let retries = node.word(2);
        if retries >= MOVE_RETRY_CAP {
            world.call(MoveCall::SetLockOrientation { target: INVALID, flag: 0 })?;
            return fail(world, 0x5bc100, "the move-to-object check: exceeded maximum move retries");
        }
        let area_id = world.area_object_id(area)?;
        let params = vec![Param::Object(target), Param::Int(run as i32), Param::Int((retries + 1) as i32)];
        world.call(MoveCall::AddActionToFront { kind: kind::CHECK_MOVE_TO_OBJECT, group: node.group, params })?;
        world.call(MoveCall::AddMoveToFront(move_again(node.group, point, area_id, target, run, quiet(range), 0, 0, 0)))?;
        world.call(MoveCall::AddPathfindingWait { group: node.group, seconds: 0.0 })?;
    }
    world.call(MoveCall::SetLockOrientation { target: INVALID, flag: 0 })?;
    Ok(COMPLETE)
}

/// (action 0x11, after a move to an object within a radius): the object (word 0)
/// run (1), the move's range (2), the range to be within (3), a word (4), the list mode (5) and a
/// word (6) the move gets as its bit 10. The object must be a game object with an AsSWSObject; its
/// use point and range; its area or, for a creature in none, the module's and its bound point; no
/// area, or the creature in none, fails. In range is GetIsInUseRange(object, the range less the use
/// range (0 when that is below 0), the list mode, 0); out of it, or in another area: the check
/// again (the node's range unchanged), a move to the use point (bit 9 set), a wait. 2.
#[allow(clippy::neg_cmp_op_on_partial_ord)] // the game's comparisons, NaN included
pub fn check_move_to_object_radius<W: MoveCheckWorld + ?Sized>(world: &mut W, node: &CheckNode) -> Checked<u32> {
    if dead_or_dying(world)? {
        return fail(world, 0x5bc24f, "the move-to-object radius check: the creature is dead (GetDead) or a party member at 0 hit points or below (GetCurrentHitPoints(0))");
    }
    let (target, run, range_a, range_b, word4) = (node.word(0), node.word(1), node.float(2), node.float(3), node.word(4));
    let list_mode = node.word(5);
    let word6 = node.word(6);
    let Some(object) = world.game_object(target)? else { return fail(world, 0x5bc35c, "the move-to-object radius check: the object is not a game object (GetGameObject)") };
    if object.null || !object.as_object {
        return fail(world, 0x5bc35c, "the move-to-object radius check: the object is null or not an object (AsSWSObject)");
    }
    let (mut point, use_range) = world.use_range(target)?;
    let mut area = world.object_area(target, true)?;
    if world.object_area(target, true)? == 0 {
        if !object.as_creature {
            return fail(world, 0x5bc41b, "the move-to-object radius check: the object is in no area and is not a creature");
        }
        area = world.module_area()?;
        point = world.creature_bound_at(target)?;
    }
    if area == 0 || world.area()? == 0 {
        return fail(world, 0x5bc43a, "the move-to-object radius check: the object or the creature is in no area");
    }
    let elsewhere = area != world.area()?;
    // : at or above 0 (or NaN) the
    // difference as it stands, else 0; stored as a double, then as a float.
    // The choice goes through an opaque flag: written as a select on the comparison, the release
    // build makes it a `maxss`, which answers +0 for a difference of -0 where the engine keeps -0.
    let left = w(range_b) - w(use_range);
    let keep = std::hint::black_box(!(left < 0.0));
    let extra = if keep { r(left) } else { 0.0 };
    let in_range = world.in_use_range(target, extra, list_mode, 0)?;
    if elsewhere || !in_range {
        let retries = node.word(7);
        if retries >= MOVE_RETRY_CAP {
            return fail(world, 0x5bc500, "the move-to-object radius check: exceeded maximum move retries");
        }
        let area_id = world.area_object_id(area)?;
        let params = vec![
            Param::Object(target),
            Param::Int(run as i32),
            Param::Float(range_a),
            Param::Float(range_b),
            Param::Int(word4 as i32),
            Param::Int(list_mode as i32),
            Param::Int(word6 as i32),
            Param::Int((retries + 1) as i32),
        ];
        world.call(MoveCall::AddActionToFront { kind: kind::CHECK_MOVE_TO_OBJECT_RADIUS, group: node.group, params })?;
        world.call(MoveCall::AddMoveToFront(move_again(node.group, point, area_id, target, run, quiet(range_a), 0, 1, word6)))?;
        world.call(MoveCall::AddPathfindingWait { group: node.group, seconds: 0.0 })?;
    }
    Ok(COMPLETE)
}

pub fn check_move_to_object_radius_refusal<W: MoveCheckWorld + ?Sized>(world: &mut W, node: &CheckNode) -> Checked<Option<&'static str>> {
    if world.dead()? == 1 {
        return Ok(Some("GetDead answers 1"));
    }
    if world.party_member()? && world.current_hit_points()? <= 0 {
        return Ok(Some("a party member at 0 hit points or below"));
    }
    let target = node.word(0);
    let Some(object) = world.game_object(target)? else {
        return Ok(Some("the target is not an object of the game"));
    };
    if object.null {
        return Ok(Some("the target's object pointer is null"));
    }
    if !object.as_object {
        return Ok(Some("the target has no AsSWSObject"));
    }
    let mut area = world.object_area(target, true)?;
    if area == 0 {
        if !object.as_creature {
            return Ok(Some("the target is in no area and is not a creature"));
        }
        area = world.module_area()?;
    }
    if area == 0 {
        return Ok(Some("the target's area (or, for a creature in none, the module's) is 0"));
    }
    if world.area()? == 0 {
        return Ok(Some("the moving creature is in no area"));
    }
    Ok(None)
}

/// Whether the creature is in an area whose id isn't `area_id` (the point checks' "elsewhere":
/// GetArea, then its ).
fn in_other_area<W: MoveCheckWorld + ?Sized>(world: &mut W, area_id: u32) -> Checked<bool> {
    let area = world.area()?;
    if area == 0 {
        return Ok(false);
    }
    Ok(area_id != world.area_object_id(area)?)
}

/// AIActionCheckMoveToPoint: a creature that can't move fails; the point
/// (words 0-2), its area (3, which must be a game object), the target (4) and run (5). In another
/// area, or no nearer than twice its radius (`(2r)² <= d²`, NaN not): the check again (the sixth
/// parameter read through the run value as an address: `memory_word`), the move and a wait. 2.
pub fn check_move_to_point<W: MoveCheckWorld + ?Sized>(world: &mut W, node: &CheckNode) -> Checked<u32> {
    if dead_or_dying(world)? {
        return fail(world, 0x5bc776, "AIActionCheckMoveToPoint: the creature is dead (GetDead) or a party member at 0 hit points or below (GetCurrentHitPoints(0))");
    }
    if !mobile(world)? {
        return fail(world, 0x5bc7aa, "AIActionCheckMoveToPoint: the creature cannot move");
    }
    let (point, area_id, target, run) = (node.point(), node.word(3), node.word(4), node.word(5));
    if world.game_object(area_id)?.is_none() {
        return fail(world, 0x5bc867, "AIActionCheckMoveToPoint: the point's area is not a game object (GetGameObject)");
    }
    let radius = f32::from_bits(world.request_word(request::RADIUS)?);
    let elsewhere = in_other_area(world, area_id)?;
    let me = world.position()?;
    let d = sub(me, point);
    let far = elsewhere || {
        let twice = r(w(radius) + w(radius));
        let square = r(w(twice) * w(twice));
        square <= dot(d, d)
    };
    if far {
        let retries = node.word(6);
        if retries >= MOVE_RETRY_CAP {
            return fail(world, 0x5bc900, "AIActionCheckMoveToPoint: exceeded maximum move retries");
        }
        let params = vec![
            Param::Float(point[0]),
            Param::Float(point[1]),
            Param::Float(point[2]),
            Param::Object(area_id),
            Param::Object(target),
            Param::Int(run as i32),
            Param::Int((retries + 1) as i32),
        ];
        world.call(MoveCall::AddActionToFront { kind: kind::CHECK_MOVE_TO_POINT, group: node.group, params })?;
        world.call(MoveCall::AddMoveToFront(move_again(node.group, point.map(quiet), area_id, target, run, 0.0, 0, 0, 0)))?;
        world.call(MoveCall::AddPathfindingWait { group: node.group, seconds: 0.0 })?;
    }
    Ok(COMPLETE)
}

/// AIActionCheckMoveToPointRadius: the point (words 0-2), its area (3
/// a game object), the target (4), run (5), the range (6) and a word (7) the move gets as bit 10.
/// In another area, or farther than the range plus 0.01 seen from above (z 0; `(r + 0.01)² < d²`):
/// the check again, the move within the range, a wait. 2.
pub fn check_move_to_point_radius<W: MoveCheckWorld + ?Sized>(world: &mut W, node: &CheckNode) -> Checked<u32> {
    if dead_or_dying(world)? {
        return fail(world, 0x5bcad6, "AIActionCheckMoveToPointRadius: the creature is dead (GetDead) or a party member at 0 hit points or below (GetCurrentHitPoints(0))");
    }
    let (point, area_id, target, run, range, word7) = (node.point(), node.word(3), node.word(4), node.word(5), node.float(6), node.word(7));
    if world.game_object(area_id)?.is_none() {
        return fail(world, 0x5bcbbd, "AIActionCheckMoveToPointRadius: the point's area is not a game object (GetGameObject)");
    }
    let elsewhere = in_other_area(world, area_id)?;
    let me = world.position()?;
    let mut d = sub(me, point);
    d[2] = 0.0;
    let far = elsewhere || {
        let reach = r(w(range) + RANGE_SLACK);
        let square = r(w(reach) * w(reach));
        square < dot(d, d)
    };
    if far {
        let retries = node.word(8);
        if retries >= MOVE_RETRY_CAP {
            return fail(world, 0x5bcc00, "AIActionCheckMoveToPointRadius: exceeded maximum move retries");
        }
        let params = vec![
            Param::Float(point[0]),
            Param::Float(point[1]),
            Param::Float(point[2]),
            Param::Object(area_id),
            Param::Object(target),
            Param::Int(run as i32),
            Param::Float(range),
            Param::Int(word7 as i32),
            Param::Int((retries + 1) as i32),
        ];
        world.call(MoveCall::AddActionToFront { kind: kind::CHECK_MOVE_TO_POINT_RADIUS, group: node.group, params })?;
        world.call(MoveCall::AddMoveToFront(move_again(node.group, point.map(quiet), area_id, target, run, quiet(range), 0, 0, word7)))?;
        world.call(MoveCall::AddPathfindingWait { group: node.group, seconds: 0.0 })?;
    }
    Ok(COMPLETE)
}

/// AIActionCheckMoveToFollowRadius: the point (words 0-2), its area (3, a
/// game object) and the range (6). In another area, or farther than the range plus 0.01 (z
/// included): the creature's client party entry (by its server id) gets kind 5. 2.
pub fn check_move_to_follow_radius<W: MoveCheckWorld + ?Sized>(world: &mut W, node: &CheckNode) -> Checked<u32> {
    if dead_or_dying(world)? {
        return fail(world, 0x5bce36, "AIActionCheckMoveToFollowRadius: the creature is dead (GetDead) or a party member at 0 hit points or below (GetCurrentHitPoints(0))");
    }
    let (point, area_id, range) = (node.point(), node.word(3), node.float(6));
    if world.game_object(area_id)?.is_none() {
        return fail(world, 0x5bcf08, "AIActionCheckMoveToFollowRadius: the point's area is not a game object (GetGameObject)");
    }
    let elsewhere = in_other_area(world, area_id)?;
    let me = world.position()?;
    let d = sub(me, point);
    let far = elsewhere || {
        let reach = r(w(range) + RANGE_SLACK);
        let square = r(w(reach) * w(reach));
        square < dot(d, d)
    };
    if far && let Some(index) = world.client_party_index()? {
        world.call(MoveCall::FollowEntryKind { index, kind: FOLLOW_KIND_RUN_BACK })?;
    }
    Ok(COMPLETE)
}

/// (action 0x3d, ActionFollowLeader): a party member with set, alive
/// (GetDead not 1, hit points above 0) and with a request, that may move. Without an area: 1. The
/// client party's leader itself fails; anyone else gets movement state 3 (the quick walk's follow
/// walk moves it) and stays: 1.
pub fn follow_leader<W: MoveCheckWorld + ?Sized>(world: &mut W) -> Checked<u32> {
    if !world.party_member()? || world.word_500()? == 0 || world.dead()? == 1 {
        return fail(world, 0x5bf881, "ActionFollowLeader: not a party member, clear, or dead (GetDead)");
    }
    if world.party_member()? && world.current_hit_points()? <= 0 {
        return fail(world, 0x5bf881, "ActionFollowLeader: a party member at 0 hit points or below");
    }
    if !world.has_request()? {
        return fail(world, 0x5bf881, "ActionFollowLeader: the creature has no pathing record");
    }
    if !mobile(world)? {
        return fail(world, 0x5bf8b2, "ActionFollowLeader: the creature cannot move");
    }
    if world.area()? == 0 {
        return Ok(IN_PROGRESS);
    }
    if world.client_leader()? == world.id() {
        return fail(world, 0x5bf91b, "ActionFollowLeader: the creature is the client party's first character, the leader: it does not follow itself");
    }
    world.call(MoveCall::MovementState(3))?;
    Ok(IN_PROGRESS)
}

pub fn follow_leader_refusal<W: MoveCheckWorld + ?Sized>(world: &mut W) -> Checked<Option<&'static str>> {
    if !world.party_member()? {
        return Ok(Some("the creature is not in the player's party"));
    }
    if world.word_500()? == 0 {
        return Ok(Some("its is 0"));
    }
    if world.dead()? == 1 {
        return Ok(Some("GetDead answers 1"));
    }
    if world.current_hit_points()? <= 0 {
        return Ok(Some("a party member at 0 hit points or below"));
    }
    if !world.has_request()? {
        return Ok(Some("it has no pathfinding request"));
    }
    if !mobile(world)? {
        return Ok(Some("it cannot move"));
    }
    if world.area()? == 0 {
        return Ok(None);
    }
    if world.client_leader()? == world.id() {
        return Ok(Some("the client party's first character, the leader, does not follow itself"));
    }
    Ok(None)
}

/// (action 0x46, ActionFollowOwner): a creature with an owner, GetDead 0
/// not a party member at 0 hit points or below, that may move. Without an area: 1. The owner (the
/// party table's lookup): at the distance (word 0) or farther seen from above
/// (`distance <= |d|`), a move to it (to the back of the queue, new group, run, within the
/// distance) and the action again after it: 2. Else 1.
#[allow(clippy::neg_cmp_op_on_partial_ord)] // the game's comparisons, NaN included
pub fn follow_owner<W: MoveCheckWorld + ?Sized>(world: &mut W, node: &CheckNode) -> Checked<u32> {
    if !world.has_owner()? || world.dead()? != 0 {
        return fail(world, 0x5bf9c3, "ActionFollowOwner: no owner or dead (GetDead)");
    }
    if world.party_member()? && world.current_hit_points()? <= 0 {
        return fail(world, 0x5bf9c3, "ActionFollowOwner: a party member at 0 hit points or below");
    }
    if !mobile(world)? {
        return fail(world, 0x5bf9f7, "ActionFollowOwner: the creature cannot move");
    }
    if world.area()? == 0 {
        return Ok(IN_PROGRESS);
    }
    let distance = node.float(0);
    let Some(owner) = world.owner()? else { return Ok(IN_PROGRESS) };
    let me = world.position()?;
    let d = sub([owner.position[0], owner.position[1], 0.0], [me[0], me[1], 0.0]);
    if !(distance <= magnitude(d)) {
        return Ok(IN_PROGRESS);
    }
    if owner.area == 0 {
        return Err(Decline);
    }
    let area_id = world.area_object_id(owner.area)?;
    world.call(MoveCall::AddMove(move_again(GROUP_NEW, owner.position, area_id, owner.id, 1, quiet(distance), 0, 0, 0)))?;
    world.call(MoveCall::AddAction { kind: kind::FOLLOW_OWNER, group: GROUP_NEW, params: vec![Param::Float(distance)] })?;
    Ok(COMPLETE)
}

/// The handler for an action kind, by RunActions' switch (the creature's).
pub fn run<W: MoveCheckWorld + ?Sized>(world: &mut W, kind: u32, node: &CheckNode) -> Option<Checked<u32>> {
    Some(match kind {
        kind::CHECK_MOVE_TO_OBJECT => check_move_to_object(world, node),
        kind::CHECK_MOVE_AWAY_FROM_OBJECT => check_move_away_from_object(world, node),
        kind::CHECK_INTER_AREA_PATHFINDING => check_inter_area_pathfinding(world, node),
        kind::CHECK_MOVE_TO_POINT => check_move_to_point(world, node),
        kind::CHECK_MOVE_TO_OBJECT_RADIUS => check_move_to_object_radius(world, node),
        kind::CHECK_MOVE_TO_POINT_RADIUS => check_move_to_point_radius(world, node),
        kind::CHANGE_FACING_OBJECT => change_facing_object(world, node),
        kind::CHECK_MOVE_AWAY_FROM_LOCATION => check_move_away_from_location(world, node),
        kind::CHANGE_FACING_POINT => change_facing_point(world, node),
        kind::FOLLOW_LEADER => follow_leader(world),
        kind::CHECK_MOVE_TO_FOLLOW_RADIUS => check_move_to_follow_radius(world, node),
        kind::FOLLOW_OWNER => follow_owner(world, node),
        _ => return None,
    })
}

/// The handlers' addresses by action kind (RunActions' `CALLS`).
pub const HANDLERS: [(u32, u32, &str); 12] = [
    (kind::CHECK_MOVE_TO_OBJECT, 0x005b_bf40, "check move to object"),
    (kind::CHECK_MOVE_AWAY_FROM_OBJECT, 0x005b_b5a0, "CSWSCreature::AIActionCheckMoveAwayFromObject"),
    (kind::CHECK_INTER_AREA_PATHFINDING, 0x005b_bb70, "CSWSCreature::AIActionCheckInterAreaPathfinding"),
    (kind::CHECK_MOVE_TO_POINT, 0x005b_c700, "CSWSCreature::AIActionCheckMoveToPoint"),
    (kind::CHECK_MOVE_TO_OBJECT_RADIUS, 0x005b_c1d0, "check move to object radius"),
    (kind::CHECK_MOVE_TO_POINT_RADIUS, 0x005b_ca60, "CSWSCreature::AIActionCheckMoveToPointRadius"),
    (kind::CHANGE_FACING_OBJECT, 0x005b_b2c0, "CSWSCreature::AIActionChangeFacingObject"),
    (kind::CHECK_MOVE_AWAY_FROM_LOCATION, 0x005b_b920, "CSWSCreature::AIActionCheckMoveAwayFromLocation"),
    (kind::CHANGE_FACING_POINT, 0x005b_b470, "CSWSCreature::AIActionChangeFacingPoint"),
    (kind::FOLLOW_LEADER, 0x005b_f7f0, "follow leader"),
    (kind::CHECK_MOVE_TO_FOLLOW_RADIUS, 0x005b_cdc0, "CSWSCreature::AIActionCheckMoveToFollowRadius"),
    (kind::FOLLOW_OWNER, 0x005b_f940, "follow owner"),
];
