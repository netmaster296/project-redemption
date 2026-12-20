//! - the creature dead (GetDead), or a party member below 1 hit point, or without a pathing
//! record fails
//! - **to an object**: the node is the object (word 0) and the line test (word 1, 1 when the
//! node is shorter). The object must be there and be a CSWSObject. A door (type 10): the
//! place is closed use point for (its place less its facing), less the facing
//! scaled by twice the creature's personal space (pathing +8), and the facing there looks from
//! the door to it (normalized). A waypoint (12): its place and its facing as they stand. Any
//! other object: its place (read from the game object itself, not from its CSWSObject) and the
//! direction from that to the CSWSObject's place, normalized (the zero vector when they are
//! the same, which normalize makes (1, 0, 0)). The area is the object's; with none, a creature
//! target's last place stands in for both; with still none
//! the jump fails
//! - the search data is reset and the
//! area asked for a safe location within the range of the place
//! without one the inter-area search data is reset and the jump fails
//! - the GUI panels are closed and the waypoint path cut; for the party's first character
//! the follow data is reset at the
//! new place with the yaw of the facing (a jump to an object: the creature's own facing, read
//! before it is turned; a jump to a point: the facing the node gives)
//! - to an object the creature is turned first (SetOrientation), then: in the creature's own area
//! it is placed (SetPosition) and its subareas updated for the area; in another
//! area with a client object the subareas are updated with no area (OBJECT_INVALID), it is added
//! to the area and an enter-limbo action (0x3c) goes to the front; without a
//! client object it is added to the area and then its subareas updated for the area. To a point
//! it is placed (or moved) first and turned after (SetOrientation of the facing normalized)
//! - the inter-area check (action 4) goes to the front, the creature's is set and the
//! action is done.

use tsl_walkmesh::Vec3;

use crate::interact::{Call, Checked, Decline, Flag, INVALID, InteractWorld, Node, Outcome, kind, normalize, object_kind, scale, sub, to_front};

/// ComputeSafeLocation's default range.
pub const RANGE: f32 = 20.0;
/// The type of an area game object.
pub const AREA_TYPE: u8 = 4;
/// The object types a jump to an object lays out.
const WAYPOINT_TYPE: u8 = 12;
/// What the door's closed use point is stepped back by: twice the personal space.
const TWICE: f64 = 2.0;
/// Yaw's degrees.
const DEGREES: f64 = 57.295_776_367_187_5;

/// What the jumps read and ask beyond `InteractWorld`.
pub trait JumpWorld: InteractWorld {
    /// The creature's CPathfindInformation is there.
    fn has_pathing(&mut self) -> Checked<bool>;
    /// Its personal space (pathing +8).
    fn personal_space(&mut self) -> Checked<f32>;
    /// CSWSObject::GetArea of the object `id` (the area it is in, a handle the world gives; 0
    /// for none).
    fn area_of(&mut self, id: u32) -> Checked<u32>;
    /// The game object `id` is an area (type 4): its AsSWSArea, the area handle. None: it is not
    /// there, or not an area.
    fn area_object(&mut self, id: u32) -> Checked<Option<u32>>;
    /// The area's object id.
    fn area_object_id(&mut self, area: u32) -> Checked<u32>;
    /// CSWSModule::IsObjectInLimbo(id).
    fn in_limbo(&mut self, id: u32) -> Checked<bool>;
    /// The game object's own place (read from the pointer answers rather
    /// than from its CSWSObject).
    fn game_object_position(&mut self, id: u32) -> Checked<Vec3>;
    /// : the door's closed use point nearest `from`.
    fn door_use_point(&mut self, door: u32, from: Vec3) -> Checked<Vec3>;
    /// The object `id` is a creature (AsSWSCreature of the game object): the area it was last in
    /// and the place there.
    fn last_place(&mut self, id: u32) -> Checked<Option<(u32, Vec3)>>;
    /// CSWSArea::ComputeSafeLocation(point, range, the creature's pathing record, straight, out)
    /// on `area`: the place found, None when it answers other than 1.
    fn compute_safe_location(&mut self, area: u32, point: Vec3, range: f32, straight: u32) -> Checked<Option<Vec3>>;
    /// `ClientToServerObjectId(CClientExoApp::GetSWParty->slot 0 )` is the creature.
    fn leads_client_party(&mut self) -> Checked<bool>;
}

/// `Yaw(vector)`: the heading in degrees, atan2(-x, y) as a float times `DEGREES`
/// (0 when x and y are both 0).
pub fn yaw(v: Vec3) -> f32 {
    if v[1] == 0.0 && v[0] == 0.0 {
        return 0.0;
    }
    let heading = f64::from(-v[0]).atan2(f64::from(v[1])) as f32;
    (f64::from(heading) * DEGREES) as f32
}

/// The yaw of the node's or creature's facing as the follow reset gets it: `normalize((x, y, 0))`.
fn follow_yaw(x: f32, y: f32) -> f32 {
    yaw(normalize([x, y, 0.0]))
}

/// The dead-or-dying, pathing-record preamble both handlers share; a refusal names the
/// handler's failure exits `exits` (dead or dying, no pathing record) and its `tests`.
fn start<W: JumpWorld + ?Sized>(world: &mut W, exits: [u32; 2], tests: [&'static str; 3]) -> Checked<Option<u32>> {
    let me = world.actor();
    if world.dead(me)? {
        world.refused(exits[0], tests[0]);
        return Ok(None);
    }
    // `cmp, 0; GetCurrentHitPoints(0) <= 0`.
    if world.creature(me)?.is_some_and(|c| c.party) && world.current_hit_points(me)? <= 0 {
        world.refused(exits[0], tests[1]);
        return Ok(None);
    }
    if !world.has_pathing()? {
        world.refused(exits[1], tests[2]);
        return Ok(None);
    }
    Ok(Some(me))
}

/// The end both handlers share once a place is found: the panels, the waypoint path, the follow
/// reset (with `yaw`, for the party's first character), then `placed` (the turn and the
/// placement, in the handler's order), the inter-area check and the flag.
fn finish<W: JumpWorld + ?Sized>(world: &mut W, group: u16, area: u32, spot: Vec3, yaw_of: f32, turn_first: Option<Vec3>, turn_after: Option<Vec3>) -> Checked<Outcome> {
    let me = world.actor();
    world.call(Call::AutoClosePanels { id: me })?;
    world.call(Call::CutWaypointPath { id: me })?;
    if world.leads_client_party()? {
        world.call(Call::ResetFollow { position: spot, yaw: yaw_of })?;
    }
    let client = world.has_client_object(me)?;
    if let Some(facing) = turn_first {
        world.call(Call::SetOrientation { id: me, facing })?;
    }
    if world.area_of(me)? == area {
        world.call(Call::SetPosition { id: me, position: spot })?;
        let id = world.area_object_id(area)?;
        world.call(Call::UpdateSubareas { id: me, position: spot, area: id, events: 1 })?;
    } else {
        if client {
            world.call(Call::UpdateSubareas { id: me, position: spot, area: INVALID, events: 1 })?;
        }
        world.call(Call::CreatureAddToArea { id: me, area, position: spot })?;
        if !client {
            let id = world.area_object_id(area)?;
            world.call(Call::UpdateSubareas { id: me, position: spot, area: id, events: 1 })?;
        } else {
            to_front(world, kind::ENTER_LIMBO, group, Vec::new())?;
        }
    }
    if let Some(facing) = turn_after {
        world.call(Call::SetOrientation { id: me, facing })?;
    }
    to_front(world, kind::CHECK_INTER_AREA_PATHFINDING, group, Vec::new())?;
    world.call(Call::SetFlag { id: me, flag: Flag::Jumped, value: 1 })?;
    Ok(Outcome::Complete)
}

/// The search data reset and the safe location asked for: None (the inter-area data reset) when
/// the area has no room.
fn safe_place<W: JumpWorld + ?Sized>(world: &mut W, area: u32, point: Vec3, range: f32, straight: u32) -> Checked<Option<Vec3>> {
    let me = world.actor();
    world.call(Call::ResetInterTileSearch { id: me })?;
    world.call(Call::ResetGridSearch { id: me })?;
    world.call(Call::SetPathingOwner { id: me })?;
    let spot = world.compute_safe_location(area, point, range, straight)?;
    if spot.is_none() {
        world.call(Call::ResetInterAreaSearch { id: me })?;
    }
    Ok(spot)
}

/// CSWSCreature::AIActionJumpToPoint.
pub fn ai_action_jump_to_point<W: JumpWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let tests = [
        "AIActionJumpToPoint: the creature is dead (GetDead)",
        "AIActionJumpToPoint: a party member below 1 hit point (GetCurrentHitPoints(0))",
        "AIActionJumpToPoint: the creature has no pathing record",
    ];
    let Some(me) = start(world, [0x5be9cf, 0x5be9e8], tests)? else { return Ok(Outcome::Failed) };
    if world.area_of(me)? == 0 && world.in_limbo(me)? {
        world.call(Call::LeaveLimbo { id: me })?;
    }
    let mut straight = 1u32;
    let mut range = RANGE;
    let own = world.object(me)?.ok_or(Decline)?;
    let (mut fx, mut fy) = (own.facing[0], own.facing[1]);
    let point = [node.float(0), node.float(1), node.float(2)];
    let area_id = node.object(3);
    if node.count() >= 5 {
        straight = node.word(4);
    }
    if node.count() >= 6 {
        range = node.float(5);
    }
    if node.count() >= 7 {
        fx = node.float(6);
        fy = node.float(7);
    }
    // The creature's own area, read here and not used again by the engine.
    world.area_of(me)?;
    let Some(area) = world.area_object(area_id)? else {
        return crate::interact::refuse(world, 0x5bebdf, "AIActionJumpToPoint: the node's area is not a game object or not an area");
    };
    let Some(spot) = safe_place(world, area, point, range, (straight != 0) as u32)? else {
        return crate::interact::refuse(world, 0x5bef92, "AIActionJumpToPoint: no safe place near the point (ComputeSafeLocation)");
    };
    let facing = normalize([fx, fy, 0.0]);
    finish(world, node.group, area, spot, follow_yaw(fx, fy), None, Some(facing))
}

/// CSWSCreature::AIActionJumpToObject.
pub fn ai_action_jump_to_object<W: JumpWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let tests = [
        "AIActionJumpToObject: the creature is dead (GetDead)",
        "AIActionJumpToObject: a party member below 1 hit point (GetCurrentHitPoints(0))",
        "AIActionJumpToObject: the creature has no pathing record",
    ];
    let Some(me) = start(world, [0x5be26f, 0x5be288], tests)? else { return Ok(Outcome::Failed) };
    let target = node.object(0);
    let straight = if node.count() > 1 { node.word(1) } else { 1 };
    let Some(object) = world.object(target)? else {
        return crate::interact::refuse(world, 0x5be307, "AIActionJumpToObject: the target is not a game object (GetGameObject, AsSWSObject)");
    };
    let mut area = world.area_of(target)?;
    let (mut point, facing);
    match object.kind {
        object_kind::DOOR => {
            let from = sub(object.position, object.facing);
            let use_point = world.door_use_point(target, from)?;
            let space = world.personal_space()?;
            let back = (space as f64 * TWICE) as f32;
            point = sub(use_point, scale(object.facing, back));
            facing = normalize(sub(point, object.position));
        }
        WAYPOINT_TYPE => {
            point = object.position;
            facing = object.facing;
        }
        _ => {
            point = world.game_object_position(target)?;
            facing = normalize(sub(object.position, point));
        }
    }
    if area == 0
        && let Some((last, place)) = world.last_place(target)?
    {
        area = last;
        point = place;
    }
    if area == 0 {
        return crate::interact::refuse(world, 0x5be5e4, "AIActionJumpToObject: the target is in no area and has no last place");
    }
    let Some(spot) = safe_place(world, area, point, RANGE, straight)? else {
        return crate::interact::refuse(world, 0x5be922, "AIActionJumpToObject: no safe place near the target (ComputeSafeLocation)");
    };
    // The creature's facing as the follow reset reads it: before the turn.
    let own = world.object(me)?.ok_or(Decline)?;
    finish(world, node.group, area, spot, follow_yaw(own.facing[0], own.facing[1]), Some(facing), None)
}
