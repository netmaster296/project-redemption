//! Subareas: the doors, triggers, encounters and areas of effect a creature stands in or a walk
//! crosses. CSWSArea keeps them in a list their AddToArea appends to; a creature's
//! move asks which hold its new position and which its walk crossed
//! . Their shapes: a trigger's, an encounter's and a door's polygon (the door's
//! outline around its closed walkmesh), a trap trigger's circle, an area of effect's circle or
//! box.

// The engine's x87 tests treat NaN their own way; "not (a < b)" says exactly which.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use tsl_walkmesh::{Checked, Vec3};
pub use tsl_world::ObjectId;

fn w(v: f32) -> f64 {
    v as f64
}

/// : whether the segments a-b and c-d cross, seen from above, and the crossing it
/// worked out (its out-parameters, written unless the directions were found the same).
///
/// Segments pointing the same way (their directions' dot over both lengths exactly 1) never
/// cross. With one of them along y, the crossing is on that segment's x and the other's line
/// otherwise where the two lines meet (none for equal slopes). The crossing must lie within
/// both segments: by y on each where one is along y, else by x on each.
pub fn segments_meet(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> (bool, Option<[f32; 2]>) {
    let ([x1, y1], [x2, y2], [x3, y3], [x4, y4]) = (a, b, c, d);
    let along = ((w(x2) - w(x1)) * (w(x4) - w(x3)) + (w(y2) - w(y1)) * (w(y4) - w(y3))) as f32;
    let first = ((w(y2) - w(y1)) * (w(y2) - w(y1)) + (w(x2) - w(x1)) * (w(x2) - w(x1))) as f32;
    let along = (w(along) / w((w(first)).sqrt() as f32)) as f32;
    let second = ((w(y4) - w(y3)) * (w(y4) - w(y3)) + (w(x4) - w(x3)) * (w(x4) - w(x3))) as f32;
    let along = (w(along) / w((w(second)).sqrt() as f32)) as f32;
    if along == 1.0 {
        return (false, None);
    }
    // `from <= to` taken the engine's way: both orders tested, each needing the value between.
    let within = |from: f32, to: f32, v: f32| {
        let mut inside = true;
        if from <= to && !(from <= v && to >= v) {
            inside = false;
        }
        if to <= from && !(to <= v && from >= v) {
            inside = false;
        }
        inside
    };
    let between = |from: f32, to: f32, v: f32| (from <= to && from <= v && to >= v) || (to <= from && to <= v && from >= v);
    if x2 == x1 {
        let slope = ((w(y4) - w(y3)) / (w(x4) - w(x3))) as f32;
        let (ox, oy) = (x1, ((w(y3) - w(slope) * w(x3)) + w(slope) * w(x1)) as f32);
        let meets = between(y3, y4, oy) && within(x3, x4, ox) && within(y1, y2, oy);
        return (meets, Some([ox, oy]));
    }
    if x4 == x3 {
        let slope = ((w(y2) - w(y1)) / (w(x2) - w(x1))) as f32;
        let (ox, oy) = (x3, ((w(y1) - w(slope) * w(x1)) + w(slope) * w(x3)) as f32);
        let meets = between(y1, y2, oy) && within(x1, x2, ox) && within(y3, y4, oy);
        return (meets, Some([ox, oy]));
    }
    let first = ((w(y2) - w(y1)) / (w(x2) - w(x1))) as f32;
    let second = ((w(y4) - w(y3)) / (w(x4) - w(x3))) as f32;
    if w(second) - w(first) == 0.0 {
        return (false, None);
    }
    let inverse = (1.0 / (w(first) - w(second))) as f32;
    let ox = (((w(y3) - w(second) * w(x3)) - (w(y1) - w(first) * w(x1))) * w(inverse)) as f32;
    let oy = (w(second) * w(ox) + (w(y3) - w(second) * w(x3))) as f32;
    let meets = between(x3, x4, ox) && within(x1, x2, ox);
    (meets, Some([ox, oy]))
}

/// The polygon test CSWSTrigger::InTrigger, (an encounter) and (a
/// door's outline) share: a ray from (x, y) towards -y crosses an odd number of the polygon's
/// sides (its `count` corners in order, `corner` declining for one the game would read from
/// memory it never set). A side not along y counts where the ray meets it strictly below the
/// point, tested by x for a side more across than up (one end at or left of the point and the
/// other right of it, by the side's direction) and by height for a steeper one; a side ending
/// at the point's x counts when the point is below its end, or at or below its start.
pub fn in_polygon(count: usize, corner: impl Fn(usize) -> Checked<[f32; 3]>, x: f32, y: f32) -> Checked<bool> {
    let mut crossings: u32 = 0;
    for k in 0..count {
        let a = corner(k)?;
        let b = corner(if k + 1 == count { 0 } else { k + 1 })?;
        if a[0] != b[0] {
            let slope = ((w(b[1]) - w(a[1])) / (w(b[0]) - w(a[0]))) as f32;
            let meets = (w(a[1]) - (w(a[0]) - w(x)) * w(slope)) as f32;
            if y < meets {
                let rise = ((w(b[1]) - w(a[1])) as f32).abs();
                let run = ((w(b[0]) - w(a[0])) as f32).abs();
                let counts = if !(run < rise) {
                    if a[0] < b[0] { a[0] <= x && b[0] > x } else { b[0] < a[0] && b[0] < x && a[0] >= x }
                } else if a[1] < b[1] {
                    a[1] <= meets && b[1] > meets
                } else {
                    b[1] < a[1] && b[1] < meets && a[1] >= meets
                };
                if counts {
                    crossings += 1;
                }
            }
        }
        if x == b[0] && (y < b[1] || y <= a[1]) {
            crossings += 1;
        }
    }
    Ok(crossings % 2 == 1)
}

/// (a trigger) and (an encounter): whether the walk from `from` to
/// `to` crosses one of the polygon's sides (segments_meet, sides in order).
pub fn polygon_crossed(count: usize, corner: impl Fn(usize) -> Checked<[f32; 3]>, from: Vec3, to: Vec3) -> Checked<bool> {
    for k in 0..count {
        let a = corner(k)?;
        let b = corner(if k + 1 == count { 0 } else { k + 1 })?;
        if segments_meet([from[0], from[1]], [to[0], to[1]], [a[0], a[1]], [b[0], b[1]]).0 {
            return Ok(true);
        }
    }
    Ok(false)
}

/// : whether a point is in an area of effect: within its radius of its position
/// (the squared distance in three dimensions, a float, against the radius squared at double
/// precision), and for a box (shape 1) on the inner side of each of its four sides, corners in
/// order (a side has the point outside when (p - c) x (next - c) is above 0).
pub fn in_area_of_effect(position: Vec3, radius: f32, box_corners: Option<&[Vec3; 4]>, point: Vec3) -> bool {
    let d = [0, 1, 2].map(|i| (w(point[i]) - w(position[i])) as f32);
    let distance = ((w(d[0]) * w(d[0]) + w(d[1]) * w(d[1])) + w(d[2]) * w(d[2])) as f32;
    if w(radius) * w(radius) < w(distance) {
        return false;
    }
    let Some(corners) = box_corners else { return true };
    for k in 0..4 {
        let (c, next) = (corners[k], corners[if k == 3 { 0 } else { k + 1 }]);
        let to_point = [0, 1].map(|i| (w(point[i]) - w(c[i])) as f32);
        let side = [0, 1].map(|i| (w(next[i]) - w(c[i])) as f32);
        if 0.0 < w(to_point[1]) * w(side[0]) - w(to_point[0]) * w(side[1]) {
            return false;
        }
    }
    true
}

/// CSWCollisionMesh::GetMeshOutline, which CSWSDoor::AddToArea asks of the door's
/// closed walkmesh: the corners of the box around its vertices (in its own coordinates) at
/// its lowest height, (min x, max y), (min x, min y), (max x, min y), (max x, max y), each
/// through LocalToWorld. None for a walkmesh without vertices.
pub fn mesh_outline(mesh: &tsl_walkmesh::MeshRef) -> Option<[Vec3; 4]> {
    let mut vertices = mesh.vertices.iter();
    let first = *vertices.next()?;
    let (mut min, mut max) = (first, first);
    for v in vertices {
        for i in 0..3 {
            if max[i] < v[i] {
                max[i] = v[i];
            }
            if v[i] < min[i] {
                min[i] = v[i];
            }
        }
    }
    let corners = [[min[0], max[1], min[2]], [min[0], min[1], min[2]], [max[0], min[1], min[2]], [max[0], max[1], min[2]]];
    Some(corners.map(|c| if mesh.world_space { c } else { mesh.placement.to_world(c) }))
}

/// : whether the walk from `from` to `to` crosses an area of effect, seen from
/// above.
///
/// A box (any shape but 0) in an area: the walk crosses one of its four sides (segments_meet
/// corners in order; `corners` declining when the game would read memory it never set). A
/// circle (`position` from GetPosition, which declines where the game's recurses without end):
/// along a walk with the same x at both ends, the circle's half-chord h on that line (the
/// distance d = position.x - x, a float, beyond the radius either way and it misses) and the
/// walk's lower and higher y; otherwise the line y = m x + c through the walk, its crossings
/// with the circle from a quadratic (m, c, a = m^2 + 1, b and the constant term each a float)
/// and the walk's lower and higher x. In both the game's test is reversed (it asks for the
/// crossing to be at or below the lower end and at or above the higher one), so a crossing
/// counts only on a walk whose ends share that coordinate; and the quadratic's constant term
/// subtracts (c - position.y)^2 where the circle adds it. Reproduced as the game has it.
pub fn aoe_crossed(boxed: bool, in_area: bool, position: Checked<Vec3>, radius: f32, corners: Checked<[Vec3; 4]>, from: Vec3, to: Vec3) -> Checked<bool> {
    if boxed {
        if !in_area {
            return Ok(false);
        }
        let c = corners?;
        for k in 0..4 {
            let next = if k == 3 { 0 } else { k + 1 };
            if segments_meet([from[0], from[1]], [to[0], to[1]], [c[k][0], c[k][1]], [c[next][0], c[next][1]]).0 {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    let p = position?;
    let r = radius;
    if from[0] == to[0] {
        let d = (w(p[0]) - w(to[0])) as f32;
        if d < -r || r < d {
            return Ok(false);
        }
        let hi = if to[1] < from[1] { from[1] } else { to[1] };
        let lo = if to[1] > from[1] { from[1] } else { to[1] };
        let square = (w(r) * w(r) - w(d) * w(d)) as f32;
        let h = w(square).sqrt() as f32;
        // Each end of the chord, unrounded, against the walk's ends.
        for y in [w(p[1]) - w(h), w(p[1]) + w(h)] {
            if w(lo) >= y && w(hi) <= y {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    let m = ((w(to[1]) - w(from[1])) / (w(to[0]) - w(from[0]))) as f32;
    let c = (w(to[1]) - w(m) * w(to[0])) as f32;
    let a = (w(m) * w(m) + 1.0) as f32;
    let b = (((w(c) - w(p[1])) * w(m) - w(p[0])) * 2.0) as f32;
    let constant = ((w(p[0]) * w(p[0]) - (w(c) - w(p[1])) * (w(c) - w(p[1]))) - w(r) * w(r)) as f32;
    let discriminant = (w(b) * w(b) - w(a) * 4.0 * w(constant)) as f32;
    if discriminant < 0.0 {
        return Ok(false);
    }
    let root = w(discriminant).sqrt() as f32;
    let first = ((-w(b) - w(root)) / (w(a) * 2.0)) as f32;
    let second = ((w(root) + -w(b)) / (w(a) * 2.0)) as f32;
    let hi = if to[0] < from[0] { from[0] } else { to[0] };
    let lo = if to[0] > from[0] { from[0] } else { to[0] };
    Ok([first, second].iter().any(|&x| x <= lo && x >= hi))
}

/// What an object of the area's subarea list is to the subarea functions, read as they read
/// it: the server's GetGameObject, then the casts in their order (AsSWSTrigger,
/// AsAreaOfEffectObject, AsSWSEncounter, then AsSWSDoor).
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// CSWSTrigger: whether GetArea finds its area, its Type 2 (a trap: a circle), its position
    /// its polygon's corners in the order of its index list (Err: an index the game left
    /// unset, or past the points), and Type 1.
    Trigger { in_area: bool, trap: bool, position: Vec3, corners: Vec<Checked<Vec3>>, transition: bool },
    AreaOfEffect { in_area: bool, boxed: bool, position: Checked<Vec3>, radius: f32, corners: Checked<[Vec3; 4]> },
    /// CSWSEncounter: whether GetArea finds its area, and its polygon's corners as a trigger's.
    Encounter { in_area: bool, corners: Vec<Checked<Vec3>> },
    /// CSWSDoor: its outline's corners (as many as says: four when AddToArea
    /// registered its box, else none).
    Door { outline: Vec<Vec3> },
    /// Anything else.
    Other,
}

impl Shape {
    pub fn contains(&self, point: Vec3, trap_radius: f32) -> Checked<bool> {
        match self {
            Shape::Trigger { trap, position, corners, .. } => {
                crate::trigger::in_shape(*trap, *position, corners.len(), |k| corners[k], point, trap_radius)
            }
            Shape::AreaOfEffect { boxed, position, radius, corners, .. } => {
                let at = (*position)?;
                let corners = if *boxed { Some((*corners)?) } else { None };
                Ok(in_area_of_effect(at, *radius, corners.as_ref(), point))
            }
            Shape::Encounter { corners, .. } => in_polygon(corners.len(), |k| corners[k], point[0], point[1]),
            Shape::Door { outline } => in_polygon(outline.len(), |k| Ok(outline[k]), point[0], point[1]),
            Shape::Other => Ok(false),
        }
    }

    pub fn crossed(&self, from: Vec3, to: Vec3) -> Checked<bool> {
        match self {
            Shape::Trigger { in_area, corners, .. } | Shape::Encounter { in_area, corners } => {
                if !in_area {
                    return Ok(false);
                }
                polygon_crossed(corners.len(), |k| corners[k], from, to)
            }
            Shape::AreaOfEffect { in_area, boxed, position, radius, corners } => aoe_crossed(*boxed, *in_area, *position, *radius, *corners, from, to),
            Shape::Door { .. } | Shape::Other => Ok(false),
        }
    }

    /// What asks of a subarea it raises an event for.
    pub fn seen(&self) -> Seen {
        Seen { door: matches!(self, Shape::Door { .. }), transition_trigger: matches!(self, Shape::Trigger { transition: true, .. }) }
    }
}

/// An area's subareas as the subarea functions find them: the list and what
/// each id is.
pub trait Subareas {
    /// The area's subarea list, in order.
    fn subarea_list(&self) -> Vec<ObjectId>;
    /// What `id` is; None when the server has no object with that id.
    fn shape(&self, id: ObjectId) -> Option<Shape>;
}

pub fn subareas_at(area: &impl Subareas, point: Vec3, trap_radius: f32, found: &mut Vec<ObjectId>) -> Checked<(bool, Option<ObjectId>)> {
    let (mut any, mut gone) = (false, None);
    for id in area.subarea_list() {
        if found.contains(&id) {
            continue;
        }
        let Some(shape) = area.shape(id) else {
            gone = Some(id);
            continue;
        };
        if shape.contains(point, trap_radius)? {
            any = true;
            found.push(id);
        }
    }
    Ok((any, gone))
}

pub fn subareas_crossed(area: &impl Subareas, from: Vec3, to: Vec3, crossed: &mut Vec<ObjectId>) -> Checked<bool> {
    let mut any = false;
    for id in area.subarea_list() {
        let Some(shape) = area.shape(id) else { continue };
        if crossed.contains(&id) {
            continue;
        }
        if shape.crossed(from, to)? {
            any = true;
            crossed.push(id);
        }
    }
    Ok(any)
}

/// What asks of a subarea: whether it is a door (AsSWSDoor) and whether it is a
/// trigger of Type 1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub door: bool,
    pub transition_trigger: bool,
}

/// The creature whose subareas a move updates: its id, the subareas it was in (CSWSCreature
/// its count ), whether it is in the player's party and whether the
/// client's party has it first (CSWParty::GetIndex of its client id is 0: the leader the
/// player controls).
#[derive(Clone, Copy, Debug)]
pub struct Mover<'a> {
    pub id: ObjectId,
    pub subareas: &'a [ObjectId],
    pub party: bool,
    pub leader: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptEvent {
    /// 0xc: entered (a trigger's OnEnter, or a transition trigger's module transition; an
    /// encounter's and an area of effect's OnEnter).
    Entered,
    /// 0xd: left.
    Exited,
    /// 0x1e: a door or (with transitions on) a Type 1 trigger the party's leader walked into:
    /// the "click" a door's module transition starts from, and a trigger's OnClick.
    Clicked,
    /// The type a creature outside the party gets for a door or (with transitions on) a Type 1
    /// trigger: never set, so whatever the allocator left in the event's first word.
    Unset,
}

impl ScriptEvent {
    /// The type's number, None for the unset one.
    pub fn number(self) -> Option<u16> {
        match self {
            ScriptEvent::Entered => Some(0xc),
            ScriptEvent::Exited => Some(0xd),
            ScriptEvent::Clicked => Some(0x1e),
            ScriptEvent::Unset => None,
        }
    }
}

/// One script event a subarea change posts: CServerAIMaster::AddEventDeltaTime(0, 0, the
/// creature, the subarea, 10, a CScriptEvent of `event` whose object 0 is the creature), so
/// it reaches the subarea's EventHandler as event 10 on the next AI update, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubareaEvent {
    pub event: ScriptEvent,
    pub subarea: ObjectId,
    pub creature: ObjectId,
}

/// The event-loop number AddEventDeltaTime carries for a script event (the constant at
pub const SIGNAL_EVENT: u32 = 10;

/// 1. Each old subarea not in `now` that still exists: left (0xd), except a door. Any makes
/// the answer 1.
/// 2. Each subarea of `now` it wasn't in: entered, as 0xc; a door, or with `transitions` a
/// Type 1 trigger, is 0x1e when the mover is the party's leader, is not posted at all for
/// another party member, and goes with its type never set for a creature outside the
/// party. The answer is then 0 for that party member, else 1: the last such subarea
/// decides it (one whose object is gone counts as 1).
/// 3. Each subarea `crossed`: one it wasn't in and isn't in now, entered (0xc or 0x1e, no
/// leader test) then left; one it was in and is in now, left then entered.
pub fn subarea_events(mover: &Mover, now: &[ObjectId], crossed: Option<&[ObjectId]>, transitions: bool, events: bool, look: impl Fn(ObjectId) -> Option<Seen>) -> (bool, Vec<SubareaEvent>) {
    let mut out = Vec::new();
    let mut answer = false;
    let post = |out: &mut Vec<SubareaEvent>, event, subarea| out.push(SubareaEvent { event, subarea, creature: mover.id });
    let special = |seen: Seen| (transitions && seen.transition_trigger) || seen.door;
    for &id in mover.subareas {
        if now.contains(&id) {
            continue;
        }
        if let Some(seen) = look(id) {
            if !seen.door && events {
                post(&mut out, ScriptEvent::Exited, id);
            }
            answer = true;
        }
    }
    for &id in now {
        if mover.subareas.contains(&id) {
            continue;
        }
        let mut keep = true;
        if events && let Some(seen) = look(id) {
            let event = if !special(seen) {
                ScriptEvent::Entered
            } else if mover.party && mover.leader {
                ScriptEvent::Clicked
            } else {
                keep = !mover.party;
                ScriptEvent::Unset
            };
            if keep {
                post(&mut out, event, id);
            }
        }
        answer = keep;
    }
    for &id in crossed.unwrap_or(&[]) {
        let (was, is) = (mover.subareas.contains(&id), now.contains(&id));
        if was != is || !events {
            continue;
        }
        let Some(seen) = look(id) else { continue };
        let entered = if special(seen) { ScriptEvent::Clicked } else { ScriptEvent::Entered };
        if was {
            post(&mut out, ScriptEvent::Exited, id);
            post(&mut out, entered, id);
        } else {
            post(&mut out, entered, id);
            post(&mut out, ScriptEvent::Exited, id);
        }
    }
    (answer, out)
}

/// Where a creature's move found the subareas it crossed: computed from the walk
/// or a list the caller gives (None: no list).
#[derive(Clone, Copy, Debug)]
pub enum Crossing<'a> {
    Walked,
    Given(Option<&'a [ObjectId]>),
}

/// What a creature's move did to its subareas.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MovedSubareas {
    /// The function's answer.
    pub changed: bool,
    /// The creature's subareas from now on, when the answer took them.
    pub subareas: Option<Vec<ObjectId>>,
    /// The events posted, in order.
    pub events: Vec<SubareaEvent>,
    /// The id found with no object, which it removes from the area's list.
    pub gone: Option<ObjectId>,
}

pub fn update_on_move_to(area: &impl Subareas, mover: &Mover, from: Vec3, to: Vec3, crossing: Crossing, transitions: bool, trap_radius: f32) -> Checked<MovedSubareas> {
    let had = !mover.subareas.is_empty();
    let mut now = Vec::new();
    let (found, gone) = subareas_at(area, to, trap_radius, &mut now)?;
    let walked;
    let crossed = match crossing {
        Crossing::Walked => {
            let mut list = Vec::new();
            subareas_crossed(area, from, to, &mut list)?;
            walked = list;
            Some(&walked[..])
        }
        Crossing::Given(list) => list,
    };
    if !had && !found {
        return Ok(MovedSubareas { gone, ..MovedSubareas::default() });
    }
    let (changed, events) = subarea_events(mover, &now, crossed, transitions, true, |id| area.shape(id).map(|s| s.seen()));
    Ok(MovedSubareas { changed, subareas: changed.then_some(now), events, gone })
}

pub fn update_on_jump<S: Subareas>(area: Option<&S>, mover: &Mover, point: Vec3, events: bool, trap_radius: f32) -> Checked<MovedSubareas> {
    match area {
        Some(a) => Ok(update_on_jump_whole(Some(a), a, mover, point, events, false, &[], trap_radius)?.0),
        // No area here and no server to look the old subareas up in: none of their events.
        None => Ok(update_on_jump_whole(None::<&NoSubareas>, &NoSubareas, mover, point, events, false, &[], trap_radius)?.0),
    }
}

/// A server with no objects (every lookup finds none).
struct NoSubareas;

impl Subareas for NoSubareas {
    fn subarea_list(&self) -> Vec<ObjectId> {
        Vec::new()
    }

    fn shape(&self, _: ObjectId) -> Option<Shape> {
        None
    }
}

/// One of the creature's own areas of effect: its id and
/// whether (the server's area-of-effect lookup) finds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnAreaOfEffect {
    pub id: ObjectId,
    pub found: bool,
}

/// : 1 in the game's data and written by no code (its one reference is
/// read), so a jump always posts its events.
pub const JUMP_EVENTS_FORCED: bool = true;

#[allow(clippy::too_many_arguments)]
pub fn update_on_jump_whole<S: Subareas, O: Subareas>(
    area: Option<&S>,
    objects: &O,
    mover: &Mover,
    point: Vec3,
    events: bool,
    force_events: bool,
    own: &[OwnAreaOfEffect],
    trap_radius: f32,
) -> Checked<(MovedSubareas, Vec<ObjectId>)> {
    let events = events || force_events;
    let had = !mover.subareas.is_empty();
    let mut now = Vec::new();
    let (found, gone) = match area {
        Some(area) => subareas_at(area, point, trap_radius, &mut now)?,
        None => (false, None),
    };
    let mut moved = Vec::new();
    for aoe in own.iter().filter(|a| a.found) {
        moved.push(aoe.id);
        if !now.contains(&aoe.id) {
            now.push(aoe.id);
        }
    }
    if !had && !found {
        return Ok((MovedSubareas { gone, ..MovedSubareas::default() }, moved));
    }
    let (changed, events) = subarea_events(mover, &now, None, false, events, |id| objects.shape(id).map(|s| s.seen()));
    Ok((MovedSubareas { changed, subareas: changed.then_some(now), events, gone }, moved))
}

/// The simulation's area: its subarea list (`Area::subareas`) and its objects. Every object of
/// the area is in it (GetArea finds the area); an area of effect's position is its linked
/// object's, among the area's objects.
impl<W> Subareas for crate::area::Area<W> {
    fn subarea_list(&self) -> Vec<ObjectId> {
        self.subareas.clone()
    }

    fn shape(&self, id: ObjectId) -> Option<Shape> {
        use crate::area::Thing;
        let corners = |points: &[[u32; 3]], indices: &[Option<u32>]| -> Vec<Checked<Vec3>> {
            indices
                .iter()
                .map(|index| index.and_then(|i| points.get(i as usize)).map(|p| p.map(f32::from_bits)).ok_or(tsl_walkmesh::Bad))
                .collect()
        };
        Some(match self.objects.get(&id)? {
            Thing::Trigger(t) => Shape::Trigger {
                in_area: true,
                trap: t.is_trap != 0,
                position: t.object.position(),
                corners: corners(&t.points, &t.indices),
                transition: t.is_transition != 0,
            },
            Thing::Encounter(e) => Shape::Encounter { in_area: true, corners: corners(&e.points, &e.indices) },
            Thing::AreaOfEffect(a) => {
                let boxed = a.shape != 0;
                let linked = (!boxed && a.linked_to_object != tsl_world::INVALID.0).then(|| self.objects.get(&ObjectId(a.linked_to_object))).flatten();
                Shape::AreaOfEffect {
                    in_area: true,
                    boxed,
                    position: linked.map(|o| o.object().position()).ok_or(tsl_walkmesh::Bad),
                    radius: f32::from_bits(a.radius),
                    // CSWSAreaOfEffectObject::AddToArea works a box's corners out around
                    // GetPosition, which recurses without end for a box: the game never gets
                    // one into an area.
                    corners: Err(tsl_walkmesh::Bad),
                }
            }
            Thing::Door(_) => Shape::Door { outline: self.door_outlines.get(&id).map(|o| o.to_vec()).unwrap_or_default() },
            _ => Shape::Other,
        })
    }
}

impl<W> crate::area::Area<W> {
    /// on the area: the subareas holding `point` appended to `found` (see
    /// `subareas_at`), and a gone id taken out of the area's list.
    pub fn subareas_at(&mut self, point: Vec3, trap_radius: f32, found: &mut Vec<ObjectId>) -> Checked<bool> {
        let (any, gone) = subareas_at(&*self, point, trap_radius, found)?;
        self.forget_subarea(gone);
        Ok(any)
    }

    /// CSWSCreature::UpdateSubareasOnMoveTo for a creature of the area (see `update_on_move_to`),
    /// with the gone id taken out of the area's list.
    pub fn update_subareas_on_move_to(&mut self, mover: &Mover, from: Vec3, to: Vec3, crossing: Crossing, transitions: bool, trap_radius: f32) -> Checked<MovedSubareas> {
        let moved = update_on_move_to(&*self, mover, from, to, crossing, transitions, trap_radius)?;
        self.forget_subarea(moved.gone);
        Ok(moved)
    }

    /// for a creature jumping to `point` in the area (see `update_on_jump`).
    pub fn update_subareas_on_jump(&mut self, mover: &Mover, point: Vec3, events: bool, trap_radius: f32) -> Checked<MovedSubareas> {
        let moved = update_on_jump(Some(&*self), mover, point, events, trap_radius)?;
        self.forget_subarea(moved.gone);
        Ok(moved)
    }

    /// CExoArrayList<int>::remove on : the first occurrence of `id`.
    fn forget_subarea(&mut self, id: Option<ObjectId>) {
        if let Some(id) = id
            && let Some(at) = self.subareas.iter().position(|&s| s == id)
        {
            self.subareas.remove(at);
        }
    }
}
