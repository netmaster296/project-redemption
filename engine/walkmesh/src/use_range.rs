//! Use ranges, rewritten from the engine: where a creature stands to use an object and how
//! close that must be.
//!
//! - CSWSCreature::GetUseRange: the use point and range for a target, by its kind: a
//! creature (its position, 1.4), a trigger (its nearest point, or its position
//! for a transition), a placeable (its nearest action point, GetNearestActionPoint, 0.1 when
//! a creature can stand there, else the radius plus 0.75), a door (its use point nearest the
//! walker, with the walkmesh height; 1.0 or 0.1 or the radius plus 0.75), and
//! anything else (its position).
//! - CSWSCreature::GetIsInUseRange: a transition trigger by whether the walker
//! stands in it (CSWSTrigger::InTrigger); otherwise the use point (1.5 up) in sight from the
//! walker's eyes (1.5 up, ClearLineOfSight) and within the use range plus the extra plus 0.1
//! seen from above.
//! - What they call to find a use point: (`door_use_point`: a door's use point
//! nearest a position), (`door_use_position`: one of the use positions of the
//! walkmesh the door's animation names), (`trigger_nearest_point`) and
//! CSWSPlaceable::GetNearestActionPoint (`placeable_nearest_point`).
//!
//! The functions are pure (answers and out-parameters), but for the one thing TestSafeLocationPoint
//! does: it sets the area's walking creature to the walker's CPathfindInformation, which
//! `UseRangeWorld::set_walking_creature` stands for.
//!
//! The objects are read through `UseRangeWorld`, as the engine reads them in place: the runtime
//! over the game's memory, tsl-sim over its own doors, placeables and triggers. The use
//! positions of a door's and a placeable's walkmeshes are read as the meshes stand in memory
//! (`UseMesh`: the placement the game last wrote into them, which and
//! GetNearestActionPoint go by, not the object's current one). The queries below it are
//! tsl-walkmesh's own: PositionWalkable, ComputeHeight, TestSafeLocationPoint and the whole
//! ClearLineOfSight.

use crate::area::{compute_height, position_walkable};
use crate::geometry::{dot, dot_inline, normalize, r, sub, w};
use crate::mesh::{Bad, Checked, Placement};
use crate::safe::{AreaObjects, Walker, test_safe_location_point};
use crate::statics::{SeeThrough, Statics, clear_line_of_sight_whole};
use crate::{Rooms, Vec3};

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// CGameObject +8, the kinds GetUseRange tells apart.
pub mod kind {
    pub const CREATURE: u8 = 5;
    pub const TRIGGER: u8 = 7;
    pub const PLACEABLE: u8 = 9;
    pub const DOOR: u8 = 10;
}

/// The animations that name a door's walkmesh: closed, and open one way and
/// the other.
pub mod door_animation {
    pub const CLOSED: u32 = 0x2726;
    pub const OPEN_ONE_WAY: u32 = 0x2742;
    pub const OPEN_THE_OTHER: u32 = 0x2743;
}

/// The effect type (CGameEffect +0) a door's range looks for on the walker: the hidden icon
/// effect (EFFECT_TYPE 0x43, 67). With one, the range to a door is 1.0.
pub const EFFECT_ICON: u16 = 0x43;

/// The walker's CPathfindInformation words GetUseRange reads.
pub mod request {
    /// appearance.2da PERSPACE: the range's start.
    pub const RADIUS: usize = 0x04;
    /// The range to add when the target is the request's goal.
    pub const GOAL_RANGE: usize = 0x0c;
    /// The object the walker is going to (OBJECT_INVALID: none).
    pub const GOAL: usize = 0x38;
}

/// The use range of a creature target.
pub const CREATURE_RANGE: f32 = f32::from_bits(0x3fb3_3333);
/// The range when a creature can stand at a placeable's or door's use point.
pub const STANDING_RANGE: f32 = f32::from_bits(0x3dcc_cccd);
/// Added to a trigger's range, a placeable's or door's when nobody can stand at the point.
const TRIGGER_EXTRA: f64 = 0.5;
const POINT_EXTRA: f64 = 0.75;
/// Added to a corpse's range.
const CORPSE_EXTRA: f64 = 5.0;
/// A door's range with the icon effect on the walker, or the flag GetUseRange takes.
const NEAR_DOOR_RANGE: f32 = 1.0;
/// GetIsInUseRange: the eyes' height above the walker's feet and above the use point, and the
/// 0.1 (the float's double) it adds to the extra.
const EYES: f64 = 1.5;
const IN_RANGE_EXTRA: f64 = 0.100_000_001_490_116_12;
pub const NO_USE_POSITION: Vec3 = [-9_999_999.0; 3];
/// starting distance: a use point must be nearer than this (squared), 1000.
const FAR: f32 = 1000.0;
/// : the squared distance a polygon's nearest point must beat (1e8), the squared
/// length under which a trap's centre is the point itself (the float 0.0001), and the range
/// when ranges.2da has no entry.
const POLYGON_FAR: f32 = 100_000_000.0;
const TRAP_TOO_CLOSE: f64 = 9.999_999_747_378_752e-5;
const TRAP_RANGE_DEFAULT: f32 = 1.0;
/// ranges.2da's row for the trap range (PrimaryRange of row 0x11).
pub const TRAP_RANGE_ROW: i32 = 0x11;
/// More corners than this and the polygon is taken for garbage.
pub const MAX_CORNERS: i32 = 1 << 16;

// --- the walkmeshes' use positions -------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UseMesh {
    pub world_space: bool,
    pub placement: Placement,
    pub use_positions: [Vec3; 2],
}

impl UseMesh {
    /// CSWCollisionMesh::LocalToWorld on use position `which` (0 or 1): a mesh in
    /// area coordinates gives it as it is, the others place it. Another `which` reads past
    /// the mesh's two: declined.
    pub fn use_position(&self, which: usize) -> Checked<Vec3> {
        Ok(self.placed(*self.use_positions.get(which).ok_or(Bad)?))
    }

    fn placed(&self, p: Vec3) -> Vec3 {
        if self.world_space { p } else { self.placement.to_world(p) }
    }
}

/// (a door's use position): use position `which` of the walkmesh the door's
/// animation names (closed, open one way, the other), in area coordinates; the same constant
/// in each component for any other animation. `mesh` gives the door's walkmesh by slot (0
/// closed, 1 and 2 open), asked only for an animation that names one.
pub fn door_use_position(animation: u32, which: usize, mesh: impl FnOnce(usize) -> Checked<UseMesh>) -> Checked<Vec3> {
    let slot = match animation {
        door_animation::CLOSED => 0,
        door_animation::OPEN_ONE_WAY => 1,
        door_animation::OPEN_THE_OTHER => 2,
        _ => return Ok(NO_USE_POSITION),
    };
    mesh(slot)?.use_position(which)
}

/// The squared distance from `from` to `point`, Vector::operator-= and dotProd (each stored).
fn squared_distance(from: Vec3, point: Vec3) -> f32 {
    let d = sub(from, point);
    dot(d, d)
}

/// (a door's use point nearest `from`): of the two use positions of the walkmesh
/// the door's animation names (the closed one's when `closed_only`), the nearer one where
/// that is walkable, else the other if it is (the farther one is tried when the nearer isn't
/// walkable, but the nearer one is not when the other is the nearer); then, for a door not
/// closed, the closed walkmesh's two if one is nearer than the point found (or than 1000
/// squared, with none) and walkable. (0, 0, 0) when none is. `has_area`: the door is in an
/// area (without one nothing is walkable). `walkable`: CSWSArea::PositionWalkable.
pub fn door_use_point(
    animation: u32,
    has_area: bool,
    from: Vec3,
    closed_only: bool,
    mut mesh: impl FnMut(usize) -> Checked<UseMesh>,
    mut walkable: impl FnMut(Vec3) -> Checked<bool>,
) -> Checked<Vec3> {
    let animation = if closed_only { door_animation::CLOSED } else { animation };
    let mut best = [0.0f32; 3];
    let mut best_distance = FAR;
    let a = door_use_position(animation, 0, &mut mesh)?;
    let b = door_use_position(animation, 1, &mut mesh)?;
    let (da, db) = (squared_distance(from, a), squared_distance(from, b));
    // `fcompp; test ah, 0x41; jne`: the first is tried only if the second is farther.
    if db > da && has_area && walkable(a)? {
        best_distance = da;
        best = a;
    } else if has_area && walkable(b)? {
        best_distance = db;
        best = b;
    }
    if animation != door_animation::CLOSED {
        let a = door_use_position(door_animation::CLOSED, 0, &mut mesh)?;
        let b = door_use_position(door_animation::CLOSED, 1, &mut mesh)?;
        let (da, db) = (squared_distance(from, a), squared_distance(from, b));
        // Each is taken only if it is nearer than what is found (strictly, and not NaN).
        if best_distance > da && has_area && walkable(a)? {
            best = a;
        } else if best_distance > db && has_area && walkable(b)? {
            best = b;
        }
    }
    Ok(best)
}

/// CSWSPlaceable::GetNearestActionPoint: the placeable's own position when its
/// first use position (placed) is (0, 0, 0) in each component; else that one when the second
/// is, or when it is nearer to `from` than the second (the second when equally near, and when
/// either is NaN).
pub fn placeable_nearest_point(mesh: &UseMesh, position: Vec3, from: Vec3) -> Vec3 {
    let unset = |p: Vec3| p.iter().all(|&c| c == 0.0);
    let (first, second) = (mesh.placed(mesh.use_positions[0]), mesh.placed(mesh.use_positions[1]));
    if unset(first) {
        return position;
    }
    if unset(second) {
        return first;
    }
    // `fcomp; test ah, 0x41; jne`: the second unless the first is strictly nearer.
    if squared_distance(from, second) > squared_distance(from, first) { first } else { second }
}

// --- a trigger's nearest point -----------------------------------------------------------------------

/// A trigger as reads it: a trap is a circle around its
/// position; any other a polygon of `corners` corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TriggerShape {
    pub trap: bool,
    pub position: Vec3,
    pub corners: i32,
}

/// (a trigger's nearest point to `from`): for a trap the point of the circle of
/// `trap_range` (ranges.2da, 1.0 where the engine finds no entry) around its position toward
/// `from` (`from` itself within 0.01 of the centre); for a polygon the nearest point of its
/// edges (each from a corner to the next, the last back to the first; the point on the line
/// by the fraction of the edge, clamped), if nearer than 10000, else (0, 0, 0). `corner(k)` is
/// the point of the k-th corner (the index list's k-th entry); a corner it can't give
/// declines.
pub fn trigger_nearest_point(
    shape: &TriggerShape,
    trap_range: impl FnOnce() -> Checked<Option<f32>>,
    corner: impl Fn(usize) -> Checked<Vec3>,
    from: Vec3,
) -> Checked<Vec3> {
    if shape.trap {
        // The engine reads ranges.2da first, then looks at the distance.
        let radius = trap_range()?.unwrap_or(TRAP_RANGE_DEFAULT);
        let d = [0, 1, 2].map(|i| r(w(from[i]) - w(shape.position[i])));
        // The sum is stored as a float; `fcomp; test ah, 0x41; jne`: not above 0.0001 (or NaN).
        let sum = dot_inline(d, d);
        if !(w(sum) > TRAP_TOO_CLOSE) {
            return Ok(from);
        }
        let n = normalize(d);
        let scaled = n.map(|c| r(w(radius) * w(c)));
        return Ok([0, 1, 2].map(|i| r(w(scaled[i]) + w(shape.position[i]))));
    }
    if shape.corners > MAX_CORNERS {
        return Err(Bad);
    }
    let count = shape.corners.max(0) as usize;
    let mut best = [0.0f32; 3];
    let mut best_distance = POLYGON_FAR;
    for i in 0..count {
        let a = corner(i)?;
        let b = corner(if i + 1 == count { 0 } else { i + 1 })?;
        let v = sub(from, a);
        let e = sub(b, a);
        let along = dot(e, v);
        let length = dot_inline(e, e);
        let t = r(w(along) / w(length));
        // `t > 1`: the far end (the edge added back to the corner, stored); `t < 0`: the
        // corner; else (NaN included) the fraction of the edge from the corner.
        let closest = if t > 1.0 {
            [0, 1, 2].map(|k| r(w(e[k]) + w(a[k])))
        } else if t < 0.0 {
            a
        } else {
            let s = e.map(|c| r(w(t) * w(c)));
            [0, 1, 2].map(|k| r(w(s[k]) + w(a[k])))
        };
        let gap = sub(from, closest);
        let distance = dot_inline(gap, gap);
        // `fcompp; test ah, 0x41; jne`: replaces only a strictly nearer one (not for NaN).
        if best_distance > distance {
            best_distance = distance;
            best = closest;
        }
    }
    Ok(best)
}

// --- the world ---------------------------------------------------------------------------------------------

/// The walker as the use ranges read it: the creature's id (+4), area and position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UseWalker {
    pub id: u32,
    pub area: u32,
    pub position: Vec3,
}

/// The words of the walker's CPathfindInformation GetUseRange reads (`request`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UseRequest {
    pub radius: f32,
    pub goal_range: f32,
    pub goal: u32,
}

/// A target as GetUseRange and GetIsInUseRange read it (a CGameObject found, its CSWSObject
/// there, and an area for it: the world gives None for any that fails).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UseObject {
    /// The object's id.
    pub id: u32,
    /// CGameObject +8.
    pub kind: u8,
    pub area: u32,
    pub position: Vec3,
    pub detail: Detail,
}

/// What the kind's own cast gives (None: the cast answers null, which the engine would
/// dereference: declined).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Detail {
    Other,
    /// Kind 5: whether AsSWSCreature gives a creature with a CPathfindInformation, which the
    /// sums GetUseRange overwrites read.
    Creature { request: bool },
    Trigger(Option<Trigger>),
    Placeable(Option<Placeable>),
    Door(Option<Door>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trigger {
    pub transition: bool,
    pub shape: TriggerShape,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placeable {
    pub precise_use: bool,
    pub corpse: bool,
    pub position: Vec3,
    pub mesh: UseMesh,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Door {
    pub animation: u32,
    pub precise_use: bool,
    pub locked: bool,
}

/// What the use ranges ask of the game.
pub trait UseRangeWorld {
    /// The walker's area: its rooms, its objects (the creature list, and the doors and
    /// placeables as TestSafeLocationPoint tests them) and its static boxes (ClearLineOfSight's).
    /// Declined (`Bad`) where they can't be had.
    type Rooms: Rooms;
    type Objects: AreaObjects;
    type Statics: Statics;
    fn rooms(&self) -> Checked<&Self::Rooms>;
    fn objects(&self) -> Checked<&Self::Objects>;
    fn statics(&self) -> Checked<&Self::Statics>;
    /// surfacemat.2da's "Walk" (C2DA::GetINTEntry; None where it fails).
    fn surface_walk(&self, material: u32) -> Option<i32>;

    /// The walker (`this`) and its CPathfindInformation's words.
    fn walker(&self) -> UseWalker;
    fn request(&self) -> UseRequest;
    /// The walker as TestSafeLocationPoint reads its CPathfindInformation.
    fn safe_walker(&self) -> Walker;
    /// Whether the walker has an effect of this type (the scan GetUseRange makes of its effect
    /// list for a door); declined where the list can't be read.
    fn has_effect(&self, effect: u16) -> Checked<bool>;
    /// TestSafeLocationPoint's side effect: the area's walking creature becomes the
    /// walker's CPathfindInformation.
    fn set_walking_creature(&mut self);

    /// CServerExoApp::GetGameObject(id) and its CSWSObject, in an area: None for no object, no
    /// CSWSObject or no area.
    fn object(&self, id: u32) -> Checked<Option<UseObject>>;
    /// ClearLineOfSight's ignore list takes an id only if GetGameObject finds it and its
    /// CSWSObject answers.
    fn object_exists(&self, id: u32) -> bool;
    /// A door's walkmesh by slot (0 closed, 1 and 2 open); declined where it isn't there.
    fn door_mesh(&self, door: u32, slot: usize) -> Checked<UseMesh>;
    /// The point of a trigger's k-th corner (its index list's k-th entry); declined where the
    /// index leaves the points.
    fn trigger_corner(&self, trigger: u32, k: usize) -> Checked<Vec3>;
    /// ranges.2da's PrimaryRange at row `TRAP_RANGE_ROW`; None where the engine finds no entry
    /// (the table itself missing is declined).
    fn trap_range(&self) -> Checked<Option<f32>>;
    /// CSWSTrigger::InTrigger(position) on the trigger: its answer as the engine returns it.
    fn in_trigger(&self, trigger: u32, position: Vec3) -> Checked<u32>;
    /// The list mode's look (NoNonWalkPolysDetailed's door BlockSight): see `SeeThrough`.
    fn see_through(&self, id: u32) -> Checked<Option<bool>>;
}

/// CSWSArea::PositionWalkable on the walker's area.
fn walkable<W: UseRangeWorld + ?Sized>(world: &W, point: Vec3) -> Checked<bool> {
    position_walkable(world.rooms()?, point, |material| world.surface_walk(material))
}

/// CSWSArea::TestSafeLocationPoint(point, the walker's CPathfindInformation) on the walker's
/// area, which makes that walker the area's.
fn safe_location<W: UseRangeWorld + ?Sized>(world: &mut W, point: Vec3) -> Checked<bool> {
    let walker = world.safe_walker();
    world.set_walking_creature();
    test_safe_location_point(world.rooms()?, world.objects()?, point, &walker)
}

// --- GetUseRange ---------------------------------------------------------------------------------------------

/// What GetUseRange leaves in its out-parameters: the range (always written, first from the
/// walker's radius) and the point (None: not written, where it answers 0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UseRange {
    pub range: f32,
    pub point: Option<Vec3>,
}

impl UseRange {
    /// The answer (1 when it gave a point).
    pub fn answer(&self) -> bool {
        self.point.is_some()
    }
}

/// A door's use range, GetUseRange's last step: the walker's radius
/// plus its request's goal range when the door is the request's goal; 1.0 with the hidden icon
/// effect on the walker or with `flag6`; 0.1 for a PreciseUse door that is locked (`precise_locked`)
/// when `flag5` is clear and a creature can stand at the point (`safe`, asked only then: it is
/// TestSafeLocationPoint, which sets the area's walking creature); else the radius plus 0.75.
pub fn door_range(request: &UseRequest, target: u32, icon: bool, precise_locked: bool, flag5: bool, flag6: bool, safe: impl FnOnce() -> Checked<bool>) -> Checked<f32> {
    let radius = r(w(request.radius));
    Ok(if target == request.goal && request.goal != INVALID {
        r(w(radius) + w(request.goal_range))
    } else if icon || flag6 {
        NEAR_DOOR_RANGE
    } else if precise_locked && !flag5 && safe()? {
        STANDING_RANGE
    } else {
        r(w(radius) + POINT_EXTRA)
    })
}

/// What a door's GetUseRange and give for a walker, worked out ahead for a caller that
/// asks them while it can't ask the world (the attack action's head over the rules view): the use point
/// nearest the walker
/// the walker's hidden icon effect, whether the door is PreciseUse and locked, and whether a creature
/// can stand at the point (TestSafeLocationPoint, asked here whatever the flags).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DoorUse {
    pub found: Vec3,
    pub point: Vec3,
    pub icon: bool,
    pub precise_locked: bool,
    pub safe: bool,
}

/// [`DoorUse`] of the walker for the door `target`: None for no such door (as GetUseRange gives no
/// point), the world declining (`Bad`) where GetUseRange would.
pub fn door_use<W: UseRangeWorld + ?Sized>(world: &mut W, target: u32) -> Checked<Option<DoorUse>> {
    let walker = world.walker();
    let Some(object) = world.object(target)? else { return Ok(None) };
    if object.kind != kind::DOOR {
        return Ok(None);
    }
    let Detail::Door(Some(door)) = object.detail else { return Err(Bad) };
    if object.area != walker.area {
        return Err(Bad);
    }
    let icon = world.has_effect(EFFECT_ICON)?;
    let found = door_use_point(door.animation, true, walker.position, false, |slot| world.door_mesh(target, slot), |p| walkable(world, p))?;
    let z = compute_height(world.rooms()?, found, true, None)?.0;
    let point = [found[0], found[1], z];
    let safe = safe_location(world, point)?;
    Ok(Some(DoorUse { found, point, icon, precise_locked: door.precise_use && door.locked, safe }))
}

/// CSWSCreature::GetUseRange for the walker and `target`, with its two flags
/// (nonzero): `flag5` leaves the standing test of a placeable's or door's point out, `flag6`
/// makes a door's range 1.0.
pub fn get_use_range<W: UseRangeWorld + ?Sized>(world: &mut W, target: u32, flag5: bool, flag6: bool) -> Checked<UseRange> {
    let request = world.request();
    let walker = world.walker();
    let radius = r(w(request.radius));
    let Some(object) = world.object(target)? else { return Ok(UseRange { range: radius, point: None }) };
    match object.kind {
        kind::CREATURE => {
            // The engine sums the walker's and the target's request words and overwrites the
            // result; a target without a request would crash it.
            if !matches!(object.detail, Detail::Creature { request: true }) {
                return Err(Bad);
            }
            Ok(UseRange { range: CREATURE_RANGE, point: Some(object.position) })
        }
        kind::TRIGGER => {
            let Detail::Trigger(Some(trigger)) = object.detail else { return Err(Bad) };
            if trigger.transition {
                return Ok(UseRange { range: radius, point: Some(trigger.shape.position) });
            }
            let point = trigger_nearest_point(&trigger.shape, || world.trap_range(), |k| world.trigger_corner(target, k), walker.position)?;
            Ok(UseRange { range: r(w(radius) + TRIGGER_EXTRA), point: Some(point) })
        }
        kind::PLACEABLE => {
            let Detail::Placeable(Some(placeable)) = object.detail else { return Err(Bad) };
            let point = placeable_nearest_point(&placeable.mesh, placeable.position, walker.position);
            let mut range = if placeable.precise_use && !flag5 && safe_location(world, point)? { STANDING_RANGE } else { r(w(radius) + POINT_EXTRA) };
            if placeable.corpse {
                range = r(w(range) + CORPSE_EXTRA);
            }
            Ok(UseRange { range, point: Some(point) })
        }
        kind::DOOR => {
            let Detail::Door(Some(door)) = object.detail else { return Err(Bad) };
            // The height and the use point's walkability come from the door's own area.
            if object.area != walker.area {
                return Err(Bad);
            }
            let icon = world.has_effect(EFFECT_ICON)?;
            let found = door_use_point(
                door.animation,
                true,
                walker.position,
                false,
                |slot| world.door_mesh(target, slot),
                |p| walkable(world, p),
            )?;
            let z = compute_height(world.rooms()?, found, true, None)?.0;
            let point = [found[0], found[1], z];
            let range = door_range(&request, target, icon, door.precise_use && door.locked, flag5, flag6, || safe_location(world, point))?;
            Ok(UseRange { range, point: Some(point) })
        }
        _ => Ok(UseRange { range: radius, point: Some(object.position) }),
    }
}

// --- GetIsInUseRange -----------------------------------------------------------------------------------------

/// CSWSCreature::GetIsInUseRange for the walker and `target`: `extra` is added to
/// the range, `list_mode` (ClearLineOfSight's argument 7: list mode when it is 1) and `flag`
/// (GetUseRange's flag6). The answer as the engine returns it (a transition trigger's is
/// InTrigger's).
pub fn get_is_in_use_range<W: UseRangeWorld + ?Sized>(world: &mut W, target: u32, extra: f32, list_mode: u32, flag: bool) -> Checked<u32> {
    let Some(object) = world.object(target)? else { return Ok(0) };
    let walker = world.walker();
    if walker.area != object.area {
        return Ok(0);
    }
    if let Detail::Trigger(Some(trigger)) = object.detail
        && trigger.transition
    {
        return world.in_trigger(target, walker.position);
    }
    // The extra is stored with 0.1 added; the answer of GetUseRange is not looked at.
    let extra = r(w(extra) + IN_RANGE_EXTRA);
    let used = get_use_range(world, target, false, flag)?;
    let point = used.point.unwrap_or([0.0; 3]);
    let from = [walker.position[0], walker.position[1], r(w(walker.position[2]) + EYES)];
    let to = [point[0], point[1], r(w(point[2]) + EYES)];
    let ignore: Vec<u32> = [walker.id, target].into_iter().filter(|&id| world.object_exists(id)).collect();
    let see = |id: u32| world.see_through(id);
    let list = (list_mode == 1).then_some(&see as SeeThrough);
    let sight = clear_line_of_sight_whole(world.rooms()?, world.statics()?, from, to, ignore, list, false)?;
    if !sight.clear {
        return Ok(0);
    }
    // Seen from above: both heights are 0.
    let flat = sub([to[0], to[1], 0.0], [from[0], from[1], 0.0]);
    let reach = r(w(used.range) + w(extra));
    let reach = r(w(reach) * w(reach));
    let distance = dot(flat, flat);
    // `fcompp; test ah, 1; jne`: out of range when the reach is below the distance (or NaN).
    Ok(u32::from(reach >= distance))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_mesh::two_rooms;
    use crate::{Area, NoAreaObjects, StaticBox, WalkHitInfo};
    use std::cell::RefCell;
    use std::collections::HashMap;

    fn bits(v: Vec3) -> [u32; 3] {
        v.map(f32::to_bits)
    }

    fn mesh_at(position: Vec3, use_positions: [Vec3; 2]) -> UseMesh {
        UseMesh { world_space: false, placement: Placement { position, offset: [0.0; 3], orientation: [1.0, 0.0, 0.0, 0.0] }, use_positions }
    }

    // --- the use positions

    #[test]
    fn use_positions_are_placed_unless_the_mesh_is_in_area_coordinates() {
        let local = [[1.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
        let placed = mesh_at([10.0, 20.0, 1.0], local);
        assert_eq!(placed.use_position(0), Ok([11.0, 20.0, 1.0]));
        assert_eq!(placed.use_position(1), Ok([10.0, 22.0, 1.0]));
        assert_eq!(placed.use_position(2), Err(Bad));
        let world = UseMesh { world_space: true, ..placed };
        assert_eq!(world.use_position(0), Ok(local[0]));
        // A turn about z by a quarter: w = x = 0, y = 0, z = 0.7071.
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let turned = UseMesh { placement: Placement { orientation: [h, 0.0, 0.0, h], ..placed.placement }, ..placed };
        let p = turned.use_position(0).unwrap();
        assert!((p[0] - 10.0).abs() < 1e-5 && (p[1] - 21.0).abs() < 1e-5, "{p:?}");
    }

    #[test]
    fn a_door_use_position_goes_by_the_animation() {
        let meshes = [
            mesh_at([0.0; 3], [[1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]),
            mesh_at([0.0; 3], [[3.0, 0.0, 0.0], [4.0, 0.0, 0.0]]),
            mesh_at([0.0; 3], [[5.0, 0.0, 0.0], [6.0, 0.0, 0.0]]),
        ];
        let at = |animation, which| door_use_position(animation, which, |slot| Ok(meshes[slot]));
        assert_eq!(at(door_animation::CLOSED, 1), Ok([2.0, 0.0, 0.0]));
        assert_eq!(at(door_animation::OPEN_ONE_WAY, 0), Ok([3.0, 0.0, 0.0]));
        assert_eq!(at(door_animation::OPEN_THE_OTHER, 1), Ok([6.0, 0.0, 0.0]));
        // Any other animation reads no mesh.
        assert_eq!(door_use_position(0x2727, 0, |_| Err(Bad)), Ok(NO_USE_POSITION));
        assert_eq!(door_use_position(door_animation::CLOSED, 0, |_| Err(Bad)), Err(Bad));
    }

    // --- the door's use point

    /// Closed use points at x = 1 and x = 9, open (one way) at x = 4 and x = 6; all at y = 0.
    fn door_meshes() -> [UseMesh; 3] {
        let at = |a: f32, b: f32| mesh_at([0.0; 3], [[a, 0.0, 0.0], [b, 0.0, 0.0]]);
        [at(1.0, 9.0), at(4.0, 6.0), at(5.0, 5.0)]
    }

    fn point_of(animation: u32, has_area: bool, from: Vec3, closed: bool, walkable: impl FnMut(Vec3) -> Checked<bool>) -> Vec3 {
        let meshes = door_meshes();
        door_use_point(animation, has_area, from, closed, |slot| Ok(meshes[slot]), walkable).unwrap()
    }

    #[test]
    fn a_closed_door_takes_the_nearer_walkable_use_point() {
        let all = |_: Vec3| Ok(true);
        assert_eq!(point_of(door_animation::CLOSED, true, [0.0; 3], false, all), [1.0, 0.0, 0.0]);
        assert_eq!(point_of(door_animation::CLOSED, true, [10.0, 0.0, 0.0], false, all), [9.0, 0.0, 0.0]);
        // The nearer not walkable: the other one.
        assert_eq!(point_of(door_animation::CLOSED, true, [0.0; 3], false, |p| Ok(p[0] != 1.0)), [9.0, 0.0, 0.0]);
        // The first is tried only when the second is the farther: here the second (nearer)
        // is not walkable, and the first is never asked about.
        let mut asked = Vec::new();
        let got = point_of(door_animation::CLOSED, true, [10.0, 0.0, 0.0], false, |p| {
            asked.push(p[0]);
            Ok(p[0] != 9.0)
        });
        assert_eq!((got, asked), ([0.0; 3], vec![9.0]));
        // Without an area nothing is walkable, and none is asked.
        assert_eq!(point_of(door_animation::CLOSED, false, [0.0; 3], false, |_| Err(Bad)), [0.0; 3]);
    }

    #[test]
    fn an_open_door_prefers_a_nearer_closed_use_point_and_the_flag_leaves_it_out() {
        let all = |_: Vec3| Ok(true);
        // Standing at x = 0.5: the open ones are at 4 and 6, the closed one at 1 is nearer.
        assert_eq!(point_of(door_animation::OPEN_ONE_WAY, true, [0.5, 0.0, 0.0], false, all), [1.0, 0.0, 0.0]);
        // Standing at x = 5.2: the open one at 6 is 0.64 away, the closed ones 4.2 and 3.8: it stays.
        assert_eq!(point_of(door_animation::OPEN_ONE_WAY, true, [5.2, 0.0, 0.0], false, all), [6.0, 0.0, 0.0]);
        // With the flag, the closed walkmesh alone is looked at.
        assert_eq!(point_of(door_animation::OPEN_ONE_WAY, true, [5.2, 0.0, 0.0], true, all), [9.0, 0.0, 0.0]);
        // The closed ones not walkable: the open one stays.
        assert_eq!(point_of(door_animation::OPEN_ONE_WAY, true, [0.5, 0.0, 0.0], false, |p| Ok(p[0] > 2.0)), [4.0, 0.0, 0.0]);
        // Nothing found yet: the closed ones need to be within 1000 squared.
        assert_eq!(point_of(door_animation::OPEN_ONE_WAY, true, [40.0, 0.0, 0.0], false, |p| Ok(p[0] == 1.0)), [0.0; 3]);
    }

    // --- the placeable's nearest action point

    #[test]
    fn a_placeable_takes_the_nearer_of_its_two_action_points() {
        let position = [5.0, 5.0, 0.0];
        let mesh = mesh_at([5.0, 5.0, 0.0], [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]]);
        assert_eq!(placeable_nearest_point(&mesh, position, [10.0, 5.0, 0.0]), [6.0, 5.0, 0.0]);
        assert_eq!(placeable_nearest_point(&mesh, position, [0.0, 5.0, 0.0]), [4.0, 5.0, 0.0]);
        // Equally near: the second.
        assert_eq!(placeable_nearest_point(&mesh, position, [5.0, 9.0, 0.0]), [4.0, 5.0, 0.0]);
        // The first (placed) at the origin in each component: the placeable's position.
        let at_origin = mesh_at([0.0; 3], [[0.0; 3], [-1.0, 0.0, 0.0]]);
        assert_eq!(placeable_nearest_point(&at_origin, position, [0.0; 3]), position);
        // The second at the origin: the first.
        let second = mesh_at([0.0; 3], [[2.0, 0.0, 0.0], [0.0; 3]]);
        assert_eq!(placeable_nearest_point(&second, position, [100.0, 0.0, 0.0]), [2.0, 0.0, 0.0]);
        // A NaN distance takes the second.
        let nan = placeable_nearest_point(&mesh, position, [f32::NAN, 0.0, 0.0]);
        assert_eq!(nan, [4.0, 5.0, 0.0]);
    }

    // --- the trigger's nearest point

    fn square() -> (TriggerShape, [Vec3; 4]) {
        let corners = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [0.0, 4.0, 0.0]];
        (TriggerShape { trap: false, position: [2.0, 2.0, 0.0], corners: 4 }, corners)
    }

    #[test]
    fn a_polygon_trigger_gives_the_nearest_point_of_its_edges() {
        let (shape, corners) = square();
        let nearest = |from: Vec3| trigger_nearest_point(&shape, || Ok(None), |k| corners.get(k).copied().ok_or(Bad), from).unwrap();
        assert_eq!(nearest([2.0, -3.0, 0.0]), [2.0, 0.0, 0.0]);
        assert_eq!(nearest([9.0, 2.0, 0.0]), [4.0, 2.0, 0.0]);
        // Beyond a corner: the corner (the far end of one edge, the start of the next).
        assert_eq!(nearest([6.0, 6.0, 0.0]), [4.0, 4.0, 0.0]);
        assert_eq!(nearest([-2.0, -2.0, 0.0]), [0.0, 0.0, 0.0]);
        // Inside: the nearest edge.
        assert_eq!(nearest([1.0, 2.0, 0.0]), [0.0, 2.0, 0.0]);
        // Farther than 10000 from every edge: nothing is found.
        assert_eq!(nearest([20000.0, 0.0, 0.0]), [0.0; 3]);
        // A corner past the points declines.
        let bad = TriggerShape { corners: 5, ..shape };
        assert_eq!(trigger_nearest_point(&bad, || Ok(None), |k| corners.get(k).copied().ok_or(Bad), [0.0; 3]), Err(Bad));
        // None or a negative count: nothing.
        let none = TriggerShape { corners: -1, ..shape };
        assert_eq!(trigger_nearest_point(&none, || Ok(None), |_| Err(Bad), [0.0; 3]), Ok([0.0; 3]));
        assert_eq!(trigger_nearest_point(&TriggerShape { corners: MAX_CORNERS + 1, ..shape }, || Ok(None), |_| Err(Bad), [0.0; 3]), Err(Bad));
        // One corner: the edge has no length (0/0), nothing is nearer.
        let one = TriggerShape { corners: 1, ..shape };
        assert_eq!(trigger_nearest_point(&one, || Ok(None), |_| Ok([1.0, 1.0, 0.0]), [0.0; 3]), Ok([0.0; 3]));
    }

    #[test]
    fn a_trap_trigger_gives_a_point_of_its_circle() {
        let shape = TriggerShape { trap: true, position: [10.0, 10.0, 1.0], corners: 0 };
        let none = |_: usize| Err(Bad);
        assert_eq!(trigger_nearest_point(&shape, || Ok(Some(2.0)), none, [20.0, 10.0, 1.0]), Ok([12.0, 10.0, 1.0]));
        // No entry in ranges.2da: 1.0.
        assert_eq!(trigger_nearest_point(&shape, || Ok(None), none, [10.0, 10.0, 11.0]), Ok([10.0, 10.0, 2.0]));
        // Within 0.01 of the centre: the point itself.
        let near = [10.005, 10.0, 1.0];
        assert_eq!(trigger_nearest_point(&shape, || Ok(Some(2.0)), none, near), Ok(near));
        // NaN is not above the limit: the point itself.
        let nan = trigger_nearest_point(&shape, || Ok(Some(2.0)), none, [f32::NAN, 0.0, 0.0]).unwrap();
        assert!(nan[0].is_nan());
    }

    /// Expected bits from a transcription of the engine's x87 steps in Python (floats rounded
    /// at each store, sums kept as doubles), on values that are not round.
    #[test]
    fn nearest_points_to_the_bit() {
        let corners = [[0.3, 0.1, 0.2], [4.7, -0.3, 0.2], [5.1, 3.9, 0.4], [-0.4, 4.4, 0.1], [-1.1, 2.2, 0.0]];
        let shape = TriggerShape { trap: false, position: [0.0; 3], corners: 5 };
        let polygon = |from: Vec3| bits(trigger_nearest_point(&shape, || Ok(None), |k| corners.get(k).copied().ok_or(Bad), from).unwrap());
        assert_eq!(polygon([2.2, 7.1, 0.3]), [0x3ff8_367e, 0x4085_fec3, 0x3e69_0d8a]);
        assert_eq!(polygon([-3.3, 1.7, 0.0]), [0xbf8c_cccd, 0x400c_cccd, 0x0]);
        assert_eq!(polygon([1.1, 2.3, 0.5]), [0xbee7_1434, 0x3f9d_0dfa, 0x3dbd_c892]);
        assert_eq!(polygon([9.3, -4.4, 1.0]), [0x4096_6666, 0xbe99_999a, 0x3e4c_cccd]);
        assert_eq!(polygon([5.0, 2.0, 0.3]), [0x409d_6e6f, 0x4000_758e, 0x3e9e_a6b0]);
        let trap = TriggerShape { trap: true, position: [10.3, 10.7, 1.1], corners: 0 };
        let circle = |from: Vec3| bits(trigger_nearest_point(&trap, || Ok(Some(2.7)), |_| Err(Bad), from).unwrap());
        assert_eq!(circle([20.9, 13.3, 1.7]), [0x414e_b16c, 0x4135_79c4, 0x3f9f_c53c]);
        assert_eq!(circle([-4.2, 3.3, 0.2]), [0x40fc_c28a, 0x4117_97b0, 0x3f73_71e6]);
    }

    // --- a world to try the whole on

    #[derive(Default)]
    struct Fake {
        area: Option<Area>,
        walker: Option<UseWalker>,
        request: Option<UseRequest>,
        objects: HashMap<u32, UseObject>,
        meshes: HashMap<(u32, usize), UseMesh>,
        corners: Vec<Vec3>,
        trap: Option<f32>,
        icon: bool,
        in_trigger: u32,
        walking: bool,
        asked: RefCell<Vec<String>>,
    }

    struct NoStatics;

    impl Statics for NoStatics {
        fn box_count(&self) -> usize {
            0
        }

        fn static_box(&self, _: usize) -> StaticBox {
            unreachable!()
        }

        fn door(&self, _: u32) -> Option<Option<u8>> {
            None
        }

        fn walkmesh_clear(&self, _: u32, _: Vec3, _: Vec3, _: f32, _: f32, _: f32, _: Option<&mut WalkHitInfo>) -> Checked<bool> {
            Ok(true)
        }
    }

    const ME: u32 = 0x10;

    impl Fake {
        fn new() -> Fake {
            Fake {
                area: Some(two_rooms()),
                walker: Some(UseWalker { id: ME, area: 7, position: [1.0, 1.0, 0.0] }),
                request: Some(UseRequest { radius: 0.5, goal_range: 2.0, goal: INVALID }),
                ..Fake::default()
            }
        }

        fn with(mut self, id: u32, kind: u8, position: Vec3, detail: Detail) -> Fake {
            self.objects.insert(id, UseObject { id, kind, area: 7, position, detail });
            self
        }
    }

    impl UseRangeWorld for Fake {
        type Rooms = Area;
        type Objects = NoAreaObjects;
        type Statics = NoStatics;

        fn rooms(&self) -> Checked<&Area> {
            self.area.as_ref().ok_or(Bad)
        }

        fn objects(&self) -> Checked<&NoAreaObjects> {
            Ok(&NoAreaObjects)
        }

        fn statics(&self) -> Checked<&NoStatics> {
            Ok(&NoStatics)
        }

        fn surface_walk(&self, material: u32) -> Option<i32> {
            self.area.as_ref().map(|a| a.materials.walk(material))
        }

        fn walker(&self) -> UseWalker {
            self.walker.unwrap()
        }

        fn request(&self) -> UseRequest {
            self.request.unwrap()
        }

        fn safe_walker(&self) -> Walker {
            Walker::new(ME, 0.3, 0.5, 1.0)
        }

        fn has_effect(&self, effect: u16) -> Checked<bool> {
            self.asked.borrow_mut().push(format!("effect {effect:#x}"));
            Ok(self.icon)
        }

        fn set_walking_creature(&mut self) {
            self.walking = true;
        }

        fn object(&self, id: u32) -> Checked<Option<UseObject>> {
            Ok(self.objects.get(&id).copied())
        }

        fn object_exists(&self, id: u32) -> bool {
            id == ME || self.objects.contains_key(&id)
        }

        fn door_mesh(&self, door: u32, slot: usize) -> Checked<UseMesh> {
            self.meshes.get(&(door, slot)).copied().ok_or(Bad)
        }

        fn trigger_corner(&self, _: u32, k: usize) -> Checked<Vec3> {
            self.corners.get(k).copied().ok_or(Bad)
        }

        fn trap_range(&self) -> Checked<Option<f32>> {
            Ok(self.trap)
        }

        fn in_trigger(&self, _: u32, _: Vec3) -> Checked<u32> {
            Ok(self.in_trigger)
        }

        fn see_through(&self, _: u32) -> Checked<Option<bool>> {
            Ok(None)
        }
    }

    const STONE_Z: f32 = 0.0;

    #[test]
    fn a_missing_object_leaves_the_radius_and_no_point() {
        let mut world = Fake::new();
        let got = get_use_range(&mut world, 99, false, false).unwrap();
        assert_eq!((got.range, got.point, got.answer()), (0.5, None, false));
        assert_eq!(get_is_in_use_range(&mut world, 99, 0.0, 0, false), Ok(0));
    }

    #[test]
    fn a_creature_is_used_from_where_it_stands_at_1_4() {
        let mut world = Fake::new().with(5, kind::CREATURE, [3.0, 1.0, 0.0], Detail::Creature { request: true });
        let got = get_use_range(&mut world, 5, false, false).unwrap();
        assert_eq!((got.range.to_bits(), got.point), (1.4f32.to_bits(), Some([3.0, 1.0, 0.0])));
        let mut world = Fake::new().with(5, kind::CREATURE, [3.0, 1.0, 0.0], Detail::Creature { request: false });
        assert_eq!(get_use_range(&mut world, 5, false, false), Err(Bad));
    }

    #[test]
    fn other_objects_are_used_from_their_position_at_the_radius() {
        let mut world = Fake::new().with(5, 6, [3.0, 1.0, 0.0], Detail::Other);
        let got = get_use_range(&mut world, 5, false, false).unwrap();
        assert_eq!((got.range, got.point), (0.5, Some([3.0, 1.0, 0.0])));
    }

    #[test]
    fn triggers_give_their_position_or_their_nearest_point() {
        let (shape, corners) = square();
        let trigger = |transition| Detail::Trigger(Some(Trigger { transition, shape }));
        let mut world = Fake::new().with(5, kind::TRIGGER, [2.0, 2.0, 0.0], trigger(true));
        world.corners = corners.to_vec();
        let got = get_use_range(&mut world, 5, false, false).unwrap();
        assert_eq!((got.range, got.point), (0.5, Some([2.0, 2.0, 0.0])));
        let mut world = Fake::new().with(5, kind::TRIGGER, [2.0, 2.0, 0.0], trigger(false));
        world.corners = corners.to_vec();
        world.walker.as_mut().unwrap().position = [9.0, 2.0, 0.0];
        let got = get_use_range(&mut world, 5, false, false).unwrap();
        assert_eq!((got.range, got.point), (1.0, Some([4.0, 2.0, 0.0])));
        assert_eq!(get_use_range(&mut Fake::new().with(5, kind::TRIGGER, [0.0; 3], Detail::Trigger(None)), 5, false, false), Err(Bad));
    }

    #[test]
    fn placeables_ask_whether_a_creature_can_stand_at_the_point() {
        let mesh = mesh_at([2.0, 1.0, 0.0], [[1.0, 0.0, 0.0], [1.5, 0.0, 0.0]]);
        let placeable = |precise_use, corpse| Detail::Placeable(Some(Placeable { precise_use, corpse, position: [2.0, 1.0, 0.0], mesh }));
        // Not precise: the radius and 0.75, no test, the walker not set.
        let mut world = Fake::new().with(5, kind::PLACEABLE, [2.0, 1.0, 0.0], placeable(false, false));
        let got = get_use_range(&mut world, 5, false, false).unwrap();
        assert_eq!((got.range, got.point, world.walking), (1.25, Some([3.0, 1.0, 0.0]), false));
        // Precise, standing room at (3, 1): 0.1, and the area's walker set.
        let mut world = Fake::new().with(5, kind::PLACEABLE, [2.0, 1.0, 0.0], placeable(true, false));
        let got = get_use_range(&mut world, 5, false, false).unwrap();
        assert_eq!((got.range.to_bits(), got.point, world.walking), (0.1f32.to_bits(), Some([3.0, 1.0, 0.0]), true));
        // The flag leaves the test out; a corpse adds 5.
        let mut world = Fake::new().with(5, kind::PLACEABLE, [2.0, 1.0, 0.0], placeable(true, true));
        let got = get_use_range(&mut world, 5, true, false).unwrap();
        assert_eq!((got.range, world.walking), (6.25, false));
        // No room to stand (off the walkmesh): 0.75 on.
        let far = mesh_at([50.0, 1.0, 0.0], [[1.0, 0.0, 0.0], [1.5, 0.0, 0.0]]);
        let off = Detail::Placeable(Some(Placeable { precise_use: true, corpse: false, position: [50.0, 1.0, 0.0], mesh: far }));
        let mut world = Fake::new().with(5, kind::PLACEABLE, [50.0, 1.0, 0.0], off);
        assert_eq!(get_use_range(&mut world, 5, false, false).unwrap().range, 1.25);
    }

    fn door_world(door: Door) -> Fake {
        let mut world = Fake::new().with(5, kind::DOOR, [3.0, 1.0, 0.0], Detail::Door(Some(door)));
        // Closed use points at (2, 1) and (3.5, 1); the others are never asked for.
        let at = |a: f32, b: f32| mesh_at([0.0; 3], [[a, 1.0, 0.0], [b, 1.0, 0.0]]);
        world.meshes.insert((5, 0), at(2.0, 3.5));
        world
    }

    #[test]
    fn doors_give_the_nearer_use_point_at_the_walkmesh_height() {
        let door = Door { animation: door_animation::CLOSED, precise_use: false, locked: false };
        let mut world = door_world(door);
        let got = get_use_range(&mut world, 5, false, false).unwrap();
        // From (1, 1): (2, 1) is nearer. The radius and 0.75.
        assert_eq!((got.range, got.point), (1.25, Some([2.0, 1.0, STONE_Z])));
        // The icon effect (asked once, before the point): 1.0; so does flag6 (the scan still happens).
        let mut world = door_world(door);
        world.icon = true;
        assert_eq!(get_use_range(&mut world, 5, false, false).unwrap().range, 1.0);
        assert_eq!(world.asked.borrow().as_slice(), ["effect 0x43"]);
        assert_eq!(get_use_range(&mut door_world(door), 5, false, true).unwrap().range, 1.0);
        // The request's goal: its range is added.
        let mut world = door_world(door);
        world.request.as_mut().unwrap().goal = 5;
        assert_eq!(get_use_range(&mut world, 5, false, true).unwrap().range, 2.5);
        // Precise use and locked: standing room at the point gives 0.1 (and sets the walker).
        let mut world = door_world(Door { precise_use: true, locked: true, ..door });
        let got = get_use_range(&mut world, 5, false, false).unwrap();
        assert_eq!((got.range.to_bits(), world.walking), (0.1f32.to_bits(), true));
        let mut world = door_world(Door { precise_use: true, locked: false, ..door });
        assert_eq!((get_use_range(&mut world, 5, false, false).unwrap().range, world.walking), (1.25, false));
        // A door in another area: declined.
        let mut world = door_world(door);
        world.objects.get_mut(&5).unwrap().area = 8;
        assert_eq!(get_use_range(&mut world, 5, false, false), Err(Bad));
        // A mesh it can't read: declined.
        let mut world = door_world(door);
        world.meshes.clear();
        assert_eq!(get_use_range(&mut world, 5, false, false), Err(Bad));
    }

    #[test]
    fn in_use_range_is_the_distance_seen_from_above_within_the_range_and_extra() {
        // A plain object 1.0 away (radius 0.5, extra 0.1 added): in range at an extra of 0.4
        // (0.5 + 0.4 + 0.1 = 1.0), out of it below.
        let mut world = Fake::new().with(5, 6, [2.0, 1.0, 0.0], Detail::Other);
        assert_eq!(get_is_in_use_range(&mut world, 5, 0.4, 0, false), Ok(1));
        assert_eq!(get_is_in_use_range(&mut world, 5, 0.3, 0, false), Ok(0));
        // The height of the point doesn't count.
        let mut world = Fake::new().with(5, 6, [2.0, 1.0, 9.0], Detail::Other);
        assert_eq!(get_is_in_use_range(&mut world, 5, 0.4, 0, false), Ok(1));
        // Another area: 0, whatever the distance.
        let mut world = Fake::new().with(5, 6, [2.0, 1.0, 0.0], Detail::Other);
        world.objects.get_mut(&5).unwrap().area = 8;
        assert_eq!(get_is_in_use_range(&mut world, 5, 100.0, 0, false), Ok(0));
        // A NaN extra is out of range.
        let mut world = Fake::new().with(5, 6, [2.0, 1.0, 0.0], Detail::Other);
        assert_eq!(get_is_in_use_range(&mut world, 5, f32::NAN, 0, false), Ok(0));
    }

    #[test]
    fn in_use_range_asks_a_transition_trigger_whether_the_walker_is_in_it() {
        let (shape, _) = square();
        let trigger = Detail::Trigger(Some(Trigger { transition: true, shape }));
        let mut world = Fake::new().with(5, kind::TRIGGER, [2.0, 2.0, 0.0], trigger);
        world.in_trigger = 1;
        assert_eq!(get_is_in_use_range(&mut world, 5, 0.0, 0, false), Ok(1));
        world.in_trigger = 0;
        assert_eq!(get_is_in_use_range(&mut world, 5, 100.0, 0, false), Ok(0));
    }

    #[test]
    fn in_use_range_needs_a_clear_line_of_sight() {
        // The wall of the test mesh at x = 7, from y = 2 to 4 at heights 1.5 to 4.5: the eyes
        // (1.5 up) at x = 6, y = 3 on the ramp (z = 1) look through it at x = 8.
        let mut world = Fake::new().with(5, 6, [7.9, 3.0, 2.0], Detail::Other);
        world.walker.as_mut().unwrap().position = [6.0, 3.0, 1.0];
        let blocked = get_is_in_use_range(&mut world, 5, 10.0, 0, false);
        let mut clear = Fake::new().with(5, 6, [7.9, 1.0, 2.0], Detail::Other);
        clear.walker.as_mut().unwrap().position = [6.0, 1.0, 1.0];
        let open = get_is_in_use_range(&mut clear, 5, 10.0, 0, false);
        assert_eq!((blocked, open), (Ok(0), Ok(1)));
    }
}
