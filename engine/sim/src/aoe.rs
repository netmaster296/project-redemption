//! Areas of effect and the persistent-object routines
//! GetFirstInPersistentObject / GetNextInPersistentObject (one handler, for a trigger
//! an encounter or an area of effect).
//!
//! **Pure functions** (the runtime `aoe` shadow runs the same ones over the game's memory):
//! - `update_sub_areas`: which creatures of
//! the area enter or leave a circle, over the area's object list from the first object at
//! its least x; the creature's own subarea list is what remembers that
//! it is inside.
//! - `remove_from_sub_areas`: the creatures inside that are taken out.
//! - `segment_project`.
//! - `walk`: the persistent-object walk for the three shapes.
//!
//! **The simulation's side** (`Runner`): the object's making (CSWSArea::ApplyEffect's branch
//! and effect 31's apply handler ), its AIUpdate (the heartbeat, the
//! linked object it follows, the duration), RemoveFromArea, and the routines.
//!
//! What the game does that the simulation reproduces and says so:
//! - CSWSAreaOfEffectObject::GetPosition calls itself without end for a rectangle
//! (shape not 0) and for an area of effect with no linked object. UpdateSubAreas, AddToArea
//! and the point test all ask it first, so an area of effect that is not a
//! circle linked to an object cannot be made or updated: here that is a declined call
//! (`Declined`), where the game ends.
//! - UpdateSubAreas' count of the area of effect in a creature's subarea list is
//! CExoArrayList::Count(value) (how many times it is there), not a size.
//! - GetFirstObjectIndiceByX not finding an index leaves UpdateSubAreas' start at 0.

use tsl_nwscript::vm::Value;
use tsl_walkmesh::{Bad, Checked, Vec3};
use tsl_world::{AreaOfEffect, INVALID, ObjectId};

use crate::area::Thing;
use crate::events::{Data, ScriptEvent};
use crate::host::thing_kind;
use crate::script::{Answer, Observer, Runner};
use crate::subarea::{Shape, Subareas};

use tsl_nwscript::commands::kind;

fn w(x: f32) -> f64 {
    x as f64
}

/// The area of effect's circle as UpdateSubAreas reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    /// GetPosition: the linked object's.
    pub position: Vec3,
    pub radius: f32,
}

/// An entry of the area's object list: sorted by x.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub id: ObjectId,
    /// GetGameObject finds an object (and it is a CSWSObject).
    pub exists: bool,
    /// Its type byte: 5 a creature.
    pub kind: u8,
    /// Its position.
    pub position: Vec3,
    /// A creature: its subarea list holds the area of effect (Count!= 0).
    pub holds: bool,
}

/// One thing UpdateSubAreas or RemoveFromSubAreas does, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// CExoArrayList<ulong>::AddUnique(area of effect id) on the creature's subarea list.
    Add(ObjectId),
    /// CExoArrayList<int>::remove(area of effect id): the first occurrence.
    Remove(ObjectId),
    /// A CScriptEvent of type 0xc (entered) or 0xd (left) with the creature as object 0, for the
    /// area of effect: queued (AddEventDeltaTime(0, 0, creature, area of effect, 10, event)) or,
    /// for RemoveFromSubAreas(1), handed to its EventHandler at once.
    Event { entered: bool, creature: ObjectId },
}

/// CSWSArea::GetFirstObjectIndiceByX over the entries: the binary search for the
/// first object whose x is at or past `x`; None where it finds none, or meets an entry with no
/// object.
pub fn first_index_by_x(entries: &[Entry], x: f32) -> Option<usize> {
    let count = entries.len() as i32;
    let (mut low, mut high) = (0i32, count - 1);
    while low < high || low == count - 1 {
        let middle = (low + high) >> 1;
        let at = entries.get(middle as usize).filter(|e| e.exists)?.position[0];
        // x <= at is false for a NaN too: the search goes past it.
        #[allow(clippy::neg_cmp_op_on_partial_ord)]
        if !(x <= at) {
            low = middle + 1;
        } else if middle == high {
            return Some(middle as usize);
        } else {
            high = middle;
        }
    }
    (low == high).then_some(low as usize)
}

pub fn segment_project(a: Vec3, b: Vec3, p: Vec3) -> Vec3 {
    if a[0] == b[0] && a[1] == b[1] && a[2] == b[2] {
        return a;
    }
    let sub = |x: f32, y: f32| (w(x) - w(y)) as f32;
    let d = [sub(b[0], a[0]), sub(b[1], a[1]), sub(b[2], a[2])];
    let sq = |v: f32| (w(v) * w(v)) as f32;
    let mut s = ((w(sq(d[0])) + w(sq(d[1]))) + w(sq(d[2]))) as f32;
    if s != 0.0 {
        let v = [sub(p[0], a[0]), sub(p[1], a[1]), sub(p[2], a[2])];
        let dot = (w(v[2]) * w(d[2]) + (w(v[1]) * w(d[1]) + w(v[0]) * w(d[0]))) as f32;
        s = (w(dot) / w(s)) as f32;
    }
    let s = if s <= 1.0 || s.is_nan() { s } else { 1.0 };
    let s = if s < 0.0 { 0.0 } else { s };
    let scaled = [0, 1, 2].map(|i| (w(s) * w(d[i])) as f32);
    [0, 1, 2].map(|i| (w(scaled[i]) + w(a[i])) as f32)
}

/// Whether the squared distance `d` (a float) is within `radius` squared (rounded to a float):
/// the compare `fcompp; test ah, 1` makes, true for a NaN neither way.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
fn within(d: f32, radius: f32) -> bool {
    let r2 = (w(radius) * w(radius)) as f32;
    !(r2 < d) && !d.is_nan() && !r2.is_nan()
}

/// The squared length of a - b as UpdateSubAreas sums it: ((y*y + x*x) + z*z), a float.
fn squared_distance(a: Vec3, b: Vec3) -> f32 {
    let d = [0, 1, 2].map(|i| (w(a[i]) - w(b[i])) as f32);
    ((w(d[1]) * w(d[1]) + w(d[0]) * w(d[0])) + w(d[2]) * w(d[2])) as f32
}

/// The objects from the first at or past `left - radius` (`left` the least x of the position
/// and `end`; the start is 0 where the search finds none), in list order: an entry with no
/// object is passed over. A creature is inside when the squared distance to the position (a
/// float) is at most the radius squared (a float); with an `end`, when the same distance to the
/// nearest point of the segment from the position to `end` is - the point worked out from the
/// *sum* of the position and the creature's, as the game does - and such a creature farther
/// than the radius from `end` that does not hold the area of effect yet is added and sent
/// an entered event and, being taken as outside, removed and sent a left event. Then: inside
/// and not held, it is added and sent an entered event; outside and held, removed and sent a
/// left event. Any object that is not inside ends the walk when its x is more than the radius
/// past the greatest x of the position and `end`.
pub fn update_sub_areas(circle: Circle, entries: &[Entry], end: Option<Vec3>) -> Vec<Step> {
    let mut steps = Vec::new();
    let pos = circle.position;
    let r = circle.radius;
    let (mut left, mut right) = (pos[0], pos[0]);
    if let Some(e) = end {
        left = if pos[0] < e[0] { pos[0] } else { e[0] };
        right = if e[0] < pos[0] { pos[0] } else { e[0] };
    }
    let start = first_index_by_x(entries, (w(left) - w(r)) as f32).unwrap_or(0);
    for entry in &entries[start.min(entries.len())..] {
        if !entry.exists {
            continue;
        }
        let mut inside = false;
        if entry.kind == kind::CREATURE {
            let mut held = entry.holds;
            match end {
                None => inside = within(squared_distance(entry.position, pos), r),
                Some(e) => {
                    let q = [0, 1, 2].map(|i| (w(pos[i]) + w(entry.position[i])) as f32);
                    let nearest = segment_project(pos, e, q);
                    if within(squared_distance(entry.position, nearest), r) {
                        inside = true;
                        let far = (w(r) * w(r)) as f32;
                        let from_end = squared_distance(entry.position, e);
                        if far < from_end && !held {
                            inside = false;
                            held = true;
                            steps.push(Step::Add(entry.id));
                            steps.push(Step::Event { entered: true, creature: entry.id });
                        }
                    }
                }
            }
            if inside && !held {
                steps.push(Step::Add(entry.id));
                steps.push(Step::Event { entered: true, creature: entry.id });
            } else if !inside && held {
                steps.push(Step::Remove(entry.id));
                steps.push(Step::Event { entered: false, creature: entry.id });
            }
        }
        if !inside && w(circle.radius) < w(entry.position[0]) - w(right) {
            break;
        }
    }
    steps
}

pub fn remove_from_sub_areas(entries: &[Entry], inside: impl Fn(Vec3) -> bool) -> Vec<Step> {
    let mut steps = Vec::new();
    for entry in entries {
        if entry.exists && entry.kind == kind::CREATURE && inside(entry.position) && entry.holds {
            steps.push(Step::Remove(entry.id));
            steps.push(Step::Event { entered: false, creature: entry.id });
        }
    }
    steps
}

// --- the persistent-object walk -----------------------------------------------------------

/// Which object the routine was called on (the handler tries the casts in this order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch {
    Encounter,
    AreaOfEffect,
    Trigger,
}

/// What the walk's inside test says about a candidate that is in the shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Candidate {
    /// Dead (the virtual at 0x94), or a party member at 0 hit points or below: passed over.
    Skip,
    /// A living creature: the answer.
    Take,
    /// Not a creature: the game reads it as one and ends.
    NotCreature,
}

/// The routine's answer: an object or OBJECT_INVALID, and the walk index it writes (the
/// trigger's, the others' ).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Walked {
    pub found: Option<ObjectId>,
    pub write: Option<u16>,
}

/// The type filter: one OBJECT_TYPE_* bit against the object's type byte, or all (0x7fff).
pub fn type_matches(filter: i32, kind: u8) -> bool {
    filter == 0x7fff
        || matches!((filter, kind), (1, 5) | (2, 6) | (4, 7) | (8, 10) | (0x10, 0xb) | (0x20, 0xc) | (0x40, 9) | (0x80, 0xe) | (0x100, 0xd) | (0x200, 0x10))
}

/// Trigger and area of effect: the first call starts at the first object at the least x (none:
/// nothing), the next at the stored index (nothing when it is the count); from there each
/// object of the type past the greatest x ends the walk (the index set to 0), each inside one
/// that is alive is the answer (the index set past it). An encounter's next call starts one past
/// its stored index (which is one past the last answer: an object is skipped), and only the
/// first object of the type is ever tested: it is the answer when inside, else the walk ends.
/// Err for what the game cannot survive: an entry with no object (it loops without end), and
/// an encounter asked for another zone (it reads unset locals).
#[allow(clippy::too_many_arguments)]
pub fn walk(
    branch: Branch,
    first: bool,
    filter: i32,
    zone: i32,
    stored: u16,
    x: (f32, f32),
    entries: &[Entry],
    contains: impl Fn(Vec3) -> Checked<bool>,
    candidate: impl Fn(ObjectId) -> Candidate,
) -> Result<Walked, &'static str> {
    let none = Walked { found: None, write: None };
    if zone != 0 {
        return if branch == Branch::Encounter { Err("an encounter asked for a zone other than the active one") } else { Ok(none) };
    }
    let mut i = if first {
        match first_index_by_x(entries, x.0) {
            Some(i) => i,
            None => return Ok(none),
        }
    } else {
        let i = stored as usize + (branch == Branch::Encounter) as usize;
        if i == entries.len() {
            return Ok(none);
        }
        i
    };
    let mut tested = false;
    while i < entries.len() && !(branch == Branch::Encounter && tested) {
        let e = &entries[i];
        if !e.exists {
            return Err("an entry in the area's object list with no object: the game loops without end");
        }
        if !type_matches(filter, e.kind) {
            i += 1;
            continue;
        }
        tested = true;
        if x.1 < e.position[0] {
            return Ok(Walked { found: None, write: (branch != Branch::Encounter).then_some(0) });
        }
        let inside = contains(e.position).map_err(|Bad| "a shape the game's point test cannot read")?;
        if inside {
            match branch {
                Branch::Encounter => return Ok(Walked { found: Some(e.id), write: Some(i as u16 + 1) }),
                _ => match candidate(e.id) {
                    Candidate::Take => return Ok(Walked { found: Some(e.id), write: Some(i as u16 + 1) }),
                    Candidate::Skip => {}
                    Candidate::NotCreature => return Err("a living object that is not a creature inside: the game reads it as one"),
                },
            }
        }
        i += 1;
    }
    Ok(none)
}

// --- the simulation ------------------------------------------------------------------------

/// What the game does that the simulation cannot follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declined(pub &'static str);

const TRIGGER_WALK: (u16, u8) = (0x34a, 2);
const ENCOUNTER_WALK: (u16, u8) = (0x268, 2);
/// An area of effect's heartbeat interval (AIUpdate: 5999 < the milliseconds since).
const HEARTBEAT_MS: u32 = 6000;

impl Runner {
    /// The area's object list as UpdateSubAreas reads it, for the area of effect `id`.
    fn aoe_entries(&self, id: u32) -> Vec<Entry> {
        let Some(area) = self.server.area.as_ref() else { return Vec::new() };
        area.list
            .iter()
            .map(|&oid| match area.objects.get(&oid) {
                Some(t) => Entry {
                    id: oid,
                    exists: true,
                    kind: thing_kind(t),
                    position: t.object().position(),
                    holds: matches!(t, Thing::Creature(_)) && self.server.state(oid.0).is_some_and(|s| s.subareas.contains(&ObjectId(id))),
                },
                None => Entry { id: oid, exists: false, kind: 0, position: [0.0; 3], holds: false },
            })
            .collect()
    }

    /// The area of effect `id` and its circle: the linked object's position when linked, or the
    /// AoE's own world position for a stationary location-placed AoE (`ApplyEffectAtLocation`).
    pub fn aoe_circle(&self, id: u32) -> Result<Circle, Declined> {
        let Some(Thing::AreaOfEffect(a)) = self.thing(id) else { return Err(Declined("not an area of effect")) };
        let position = if a.linked_to_object != INVALID.0 {
            let Some(linked) = self.thing(a.linked_to_object) else {
                return Err(Declined("an area of effect whose linked object is gone"));
            };
            linked.object().position()
        } else {
            a.object.position()
        };
        let radius = if a.shape == 0 {
            f32::from_bits(a.radius)
        } else {
            let w = f32::from_bits(a.width);
            let l = f32::from_bits(a.length);
            (w.hypot(l) * 0.5).max(1.0)
        };
        Ok(Circle { position, radius })
    }

    /// CSWSAreaOfEffectObject::UpdateSubAreas(end) for the area of effect `id`.
    pub fn aoe_update_sub_areas(&mut self, id: u32, end: Option<Vec3>, observer: &mut dyn Observer) -> Result<(), Declined> {
        if self.server.area.is_none() {
            return Ok(());
        }
        let circle = self.aoe_circle(id)?;
        let steps = update_sub_areas(circle, &self.aoe_entries(id), end);
        self.aoe_apply_steps(id, &steps, false, observer);
        Ok(())
    }

    /// CSWSAreaOfEffectObject::RemoveFromSubAreas(immediate).
    pub fn aoe_remove_from_sub_areas(&mut self, id: u32, immediate: bool, observer: &mut dyn Observer) -> Result<(), Declined> {
        if self.server.area.is_none() {
            return Ok(());
        }
        let circle = self.aoe_circle(id)?;
        let entries = self.aoe_entries(id);
        let radius = circle.radius;
        let position = circle.position;
        let steps = remove_from_sub_areas(&entries, |p| crate::subarea::in_area_of_effect(position, radius, None, p));
        self.aoe_apply_steps(id, &steps, immediate, observer);
        Ok(())
    }

    fn aoe_apply_steps(&mut self, id: u32, steps: &[Step], immediate: bool, observer: &mut dyn Observer) {
        for step in steps {
            match *step {
                Step::Add(c) => {
                    let list = &mut self.server.state_mut(c.0).subareas;
                    if !list.contains(&ObjectId(id)) {
                        list.push(ObjectId(id));
                    }
                }
                Step::Remove(c) => {
                    let list = &mut self.server.state_mut(c.0).subareas;
                    if let Some(at) = list.iter().position(|&s| s.0 == id) {
                        list.remove(at);
                    }
                }
                Step::Event { entered, creature } => {
                    let number = if entered { tsl_events::script_event::ENTERED } else { tsl_events::script_event::EXITED };
                    let event = ScriptEvent { objects: vec![creature.0], ..ScriptEvent::new(number) };
                    if immediate {
                        let now = self.server.clock.world_time().unwrap_or((0, 0));
                        let e = crate::events::Event { day: now.0, time: now.1, caller: creature.0, object: id, kind: tsl_events::kind::SIGNAL_EVENT, data: Data::Script(event) };
                        self.deliver(e, observer);
                    } else {
                        self.signal(creature.0, id, event);
                    }
                }
            }
        }
    }

    /// CSWSAreaOfEffectObject::AIUpdate: the time since the last update and the last
    /// heartbeat; a heartbeat (OnHeartbeat, once it has had a first) every 6 s; a circle linked
    /// to an object follows it (UpdateSubAreas to its new position when in an area, then
    /// SetPosition) or, with the object gone, is destroyed (an event of type 0xb for itself)
    /// a timed one (duration type 1) counts its milliseconds down and is destroyed at 0; then its
    /// actions.
    pub fn aoe_ai_update(&mut self, id: u32, observer: &mut dyn Observer) {
        let now = self.server.clock.world_time().unwrap_or((0, 0));
        let Some(Thing::AreaOfEffect(a)) = self.thing(id) else { return };
        let (last_ai, last_hb) = (a.last_ai, (a.last_heartbeat_day, a.last_heartbeat_time));
        let elapsed = self.server.clock.since((last_ai[0], last_ai[1]));
        let since_beat = self.server.clock.since(last_hb);
        let (hb_time, hb_script, linked, shape) = (a.last_heartbeat_time, a.scripts[tsl_world::aoe::script_slot::HEARTBEAT].clone(), a.linked_to_object, a.shape);
        let (duration, duration_type) = (a.duration, a.duration_type);
        if let Some(Thing::AreaOfEffect(a)) = self.server.area.as_mut().and_then(|ar| ar.objects.get_mut(&ObjectId(id))) {
            a.last_ai = [now.0, now.1];
            a.ai_elapsed = elapsed;
        }
        if since_beat >= HEARTBEAT_MS {
            if hb_time != 0 {
                self.run_script(&hb_script, id, observer);
            }
            if let Some(Thing::AreaOfEffect(a)) = self.server.area.as_mut().and_then(|ar| ar.objects.get_mut(&ObjectId(id))) {
                a.last_heartbeat_day = now.0;
                a.last_heartbeat_time = now.1;
            }
        }
        if linked != INVALID.0 && shape == 0 {
            match self.thing(linked).map(|t| t.object().position()) {
                Some(to) => {
                    let in_area = self.thing(id).is_some_and(|t| t.object().area != INVALID);
                    if in_area && let Err(Declined(why)) = self.aoe_update_sub_areas(id, Some(to), observer) {
                        self.not_modelled(why);
                    }
                    if let Some(area) = self.server.area.as_mut() {
                        area.set_position(ObjectId(id), to.map(f32::to_bits), true);
                    }
                }
                None => self.aoe_schedule_destroy(id),
            }
        }
        if duration_type == 1 {
            if duration <= elapsed {
                self.aoe_schedule_destroy(id);
                return;
            }
            if let Some(Thing::AreaOfEffect(a)) = self.server.area.as_mut().and_then(|ar| ar.objects.get_mut(&ObjectId(id))) {
                a.duration -= elapsed;
            }
        }
        self.run_actions(id, observer);
    }

    /// AddEventDeltaTime(0, 0, id, id, 0xb, 0): the area of effect's DESTROY_OBJECT.
    fn aoe_schedule_destroy(&mut self, id: u32) {
        let s = &mut self.server;
        s.events.add_delta(&s.clock, 0, 0, id, id, tsl_events::kind::DESTROY_OBJECT, Data::None);
    }

    /// CSWSAreaOfEffectObject::RemoveFromArea for an area of effect in an area:
    /// RemoveFromSubAreas(1), out of the area's lists (its objects, its subarea list) and the
    /// linked creature's list of area-of-effect objects. The object itself is `destroy`'s.
    pub fn aoe_remove_from_area(&mut self, id: u32, observer: &mut dyn Observer) {
        if self.aoe_remove_from_sub_areas(id, true, observer).is_err() {
            self.not_modelled("RemoveFromSubAreas of an area of effect whose GetPosition recurses without end");
        }
        if let Some(area) = self.server.area.as_mut()
            && let Some(at) = area.subareas.iter().position(|&s| s.0 == id)
        {
            area.subareas.remove(at);
        }
    }

    /// Effect 31's apply handler for an effect that was kept on `object`: a
    /// CSWSAreaOfEffectObject (a new id) with the effect's creator, shape and
    /// scripts from vfx_persistent.2da's row (the effect's integer 0, as a byte), its strings 0-2
    /// as the OnEnter, OnHeartbeat and OnExit scripts when not empty, the effect's spell, linked
    /// to the object and added to the object's area at its position; the new
    /// id is written into the effect's object 0.
    pub fn aoe_make_on_object(&mut self, object: ObjectId, key: u32, effect: &tsl_rules::game_effect::GameEffect, observer: &mut dyn Observer) -> Result<u32, Declined> {
        let Some(_area_id) = self.server.area.as_ref().map(|a| a.header.id) else { return Err(Declined("no area")) };
        let Some(at) = self.creature_of(object.0).map(|c| c.data.object.position()) else { return Err(Declined("an area of effect on something that is not a creature")) };
        let now = self.server.clock.world_time().unwrap_or((0, 0));
        // : SetCreator (tsl-combat's `aoe_set_creator`): a creator creature casting a
        // spell gives its meta byte, the spell's save DC
        // and level (the spell's innate level, or the class slot's).
        let creator = effect.creator;
        let set = match self.creature_of(creator).map(|c| c.data.effect_fields.effect_spell_id) {
            Some(spell) if spell != -1 => match crate::combat::with_view(self, observer, |v| tsl_combat::cast::aoe_set_creator(v, creator, Some((ObjectId(creator), spell)))) {
                Some(Ok(set)) => set,
                _ => return Err(Declined("an area of effect's creator where the cast rules leave it")),
            },
            _ => tsl_combat::cast::AoeCreator { creator, ..Default::default() },
        };
        let Some(table) = self.server.rules.rule_tables.as_ref().and_then(|t| t.persistent.as_ref()) else { return Err(Declined("no vfx_persistent.2da")) };
        let row = effect.int_or_zero(0) as u8 as u32;
        let id = self.server.ids.allocate(false);
        let mut a = AreaOfEffect::constructed(id, now);
        a.creator = set.creator;
        if let Some(meta) = set.meta {
            a.meta_magic = meta;
        }
        if let Some(dc) = set.save_dc {
            a.spell_save_dc = dc as u32;
        }
        if let Some(level) = set.level {
            a.spell_level = level;
        }
        a.load_area_effect(row, table);
        for (i, slot) in tsl_world::aoe::script_slot::OF_EFFECT_STRING.into_iter().enumerate() {
            let text: Vec<u8> = effect.strings[i].text.clone().unwrap_or_default().into_iter().take_while(|&b| b != 0).collect();
            if !text.is_empty() {
                a.scripts[slot] = text;
            }
        }
        a.spell_id = effect.spell as u32;
        a.linked_to_object = object.0;
        let tag = a.object.tag.clone();
        // AddToArea(area, position, 1): the area, the position, the object list, the area's
        // subarea list, then UpdateSubAreas(0) - which asks GetPosition, so a rectangle or an
        // unlinked circle cannot get here.
        if a.shape != 0 {
            return Err(Declined("a rectangle's AddToArea works its corners out from GetPosition, which calls itself without end"));
        }
        a.object.set_position(at.map(f32::to_bits), false);
        let area = self.server.area.as_mut().expect("area");
        area.insert_area_of_effect(a);
        self.server.ai.add(id.0, 0);
        self.server.module.tags.add(&tag, id.0);
        if let Err(Declined(why)) = self.aoe_update_sub_areas(id.0, None, observer) {
            return Err(Declined(why));
        }
        // SetObjectID(0, id) on the creature's effect.
        if let Some(Thing::Creature(c)) = self.server.area.as_mut().and_then(|ar| ar.objects.get_mut(&object))
            && let Some(e) = c.data.effects.iter_mut().find(|e| e.key == key)
        {
            e.data.objects[0] = id.0;
        }
        Ok(id.0)
    }

    /// CSWSArea::ApplyEffect for EffectAreaOfEffect (`ApplyEffectAtLocation`): spawns a stationary
    /// AoE object at `position` with optional duration from `effect`.
    pub fn aoe_make_at_location(&mut self, position: [u32; 3], _orientation: u32, effect: &tsl_rules::game_effect::GameEffect, observer: &mut dyn Observer) -> Result<u32, Declined> {
        if self.server.area.is_none() {
            return Err(Declined("no area"));
        }
        let now = self.server.clock.world_time().unwrap_or((0, 0));
        let creator = effect.creator;
        let set = match self.creature_of(creator).map(|c| c.data.effect_fields.effect_spell_id) {
            Some(spell) if spell != -1 => match crate::combat::with_view(self, observer, |v| tsl_combat::cast::aoe_set_creator(v, creator, Some((ObjectId(creator), spell)))) {
                Some(Ok(set)) => set,
                _ => tsl_combat::cast::AoeCreator { creator, ..Default::default() },
            },
            _ => tsl_combat::cast::AoeCreator { creator, ..Default::default() },
        };
        let Some(table) = self.server.rules.rule_tables.as_ref().and_then(|t| t.persistent.as_ref()) else {
            return Err(Declined("no vfx_persistent.2da"));
        };
        let row = effect.int_or_zero(0) as u8 as u32;
        let id = self.server.ids.allocate(false);
        let mut a = AreaOfEffect::constructed(id, now);
        a.creator = set.creator;
        if let Some(meta) = set.meta {
            a.meta_magic = meta;
        }
        if let Some(dc) = set.save_dc {
            a.spell_save_dc = dc as u32;
        }
        if let Some(level) = set.level {
            a.spell_level = level;
        }
        a.load_area_effect(row, table);
        for (i, slot) in tsl_world::aoe::script_slot::OF_EFFECT_STRING.into_iter().enumerate() {
            let text: Vec<u8> = effect.strings[i].text.clone().unwrap_or_default().into_iter().take_while(|&b| b != 0).collect();
            if !text.is_empty() {
                a.scripts[slot] = text;
            }
        }
        a.spell_id = effect.spell as u32;
        a.linked_to_object = INVALID.0;
        let dur_type = effect.subtype & tsl_rules::game_effect::DURATION_BITS;
        a.duration_type = dur_type as u8;
        if dur_type == tsl_rules::game_effect::DURATION_TEMPORARY {
            let secs = f32::from_bits(effect.duration);
            a.duration = (secs.max(0.0) * 1000.0) as u32;
        }
        a.object.set_position(position, false);
        let tag = a.object.tag.clone();
        let area = self.server.area.as_mut().expect("area");
        area.insert_area_of_effect(a);
        self.server.ai.add(id.0, 0);
        self.server.module.tags.add(&tag, id.0);
        let _ = self.aoe_update_sub_areas(id.0, None, observer);
        Ok(id.0)
    }

    /// Effect 31's remove handler: the area of effect in the effect's object 0, if
    /// it is there, gets a DESTROY_OBJECT event.
    pub fn aoe_removed_by_effect(&mut self, id: u32) {
        if self.thing(id).is_some() {
            self.aoe_schedule_destroy(id);
        }
    }

    /// The routines of this module. None: another routine.
    pub fn aoe_answer(&mut self, name: &str, args: &[Value]) -> Option<Answer> {
        match name {
            "GetFirstInPersistentObject" | "GetNextInPersistentObject" => {
                let (object, filter, zone) = match (args.first()?, args.get(1)?, args.get(2)?) {
                    (Value::Object(o), Value::Int(f), Value::Int(z)) => (*o, *f, *z),
                    _ => return None,
                };
                Some(self.persistent_object(name == "GetFirstInPersistentObject", object, filter, zone))
            }
            "GetAreaOfEffectCreator" => {
                let Value::Object(o) = args.first()? else { return None };
                let creator = match self.thing(*o) {
                    Some(Thing::AreaOfEffect(a)) => a.creator,
                    _ => INVALID.0,
                };
                Some(Answer::Push(vec![Value::Object(creator)]))
            }
            _ => None,
        }
    }

    /// GetFirstInPersistentObject / GetNextInPersistentObject.
    fn persistent_object(&mut self, first: bool, object: u32, filter: i32, zone: i32) -> Answer {
        let invalid = Answer::Push(vec![Value::Object(INVALID.0)]);
        let found = |id: ObjectId| Answer::Push(vec![Value::Object(id.0)]);
        let Some(thing) = self.thing(object) else { return invalid };
        let trap_radius = crate::trigger::trap_radius(&self.server.rules);
        let (branch, x, stored) = match thing {
            Thing::Encounter(e) => {
                let stored = self.server.state(object).and_then(|s| s.handler_fields.get(&ENCOUNTER_WALK).copied()).unwrap_or(0) as u16;
                (Branch::Encounter, (f32::from_bits(e.bounds[0]), f32::from_bits(e.bounds[1])), stored)
            }
            Thing::AreaOfEffect(a) => {
                if zone != 0 {
                    return invalid;
                }
                let circle = match self.aoe_circle(object) {
                    Ok(c) => c,
                    Err(Declined(why)) => return Answer::NotModelled(why),
                };
                let (px, r) = (circle.position[0], circle.radius);
                (Branch::AreaOfEffect, ((w(px) - w(r)) as f32, (w(px) + w(r)) as f32), a.walk_index)
            }
            Thing::Trigger(t) => {
                if zone != 0 {
                    return invalid;
                }
                let Some(first_vertex) = t.points.first() else { return Answer::NotModelled("a trigger without vertices: the game reads the first one regardless") };
                let (mut least, mut greatest) = (f32::from_bits(first_vertex[0]), f32::from_bits(first_vertex[0]));
                for v in t.points.iter().skip(1) {
                    let x = f32::from_bits(v[0]);
                    if x < least {
                        least = x;
                    }
                    if greatest < x {
                        greatest = x;
                    }
                }
                let stored = self.server.state(object).and_then(|s| s.handler_fields.get(&TRIGGER_WALK).copied()).unwrap_or(0) as u16;
                (Branch::Trigger, (least, greatest), stored)
            }
            _ => return invalid,
        };
        if self.server.area.is_none() {
            return invalid;
        }
        let entries = self.aoe_entries(object);
        let area = self.server.area.as_ref().expect("area");
        let shape: Option<Shape> = area.shape(ObjectId(object));
        let contains = |p: Vec3| -> Checked<bool> {
            match (&shape, branch) {
                (Some(s), Branch::AreaOfEffect) => s.contains(p, trap_radius),
                (Some(s), _) => s.contains(p, trap_radius),
                (None, _) => Err(Bad),
            }
        };
        let candidate = |id: ObjectId| -> Candidate {
            if self.get_dead(id.0) {
                return Candidate::Skip;
            }
            match self.thing(id.0) {
                Some(Thing::Creature(c)) => {
                    let gone = (self.party_member(id.0) || c.data.party_member != 0) && self.current_hp(id.0).is_some_and(|hp| hp < 1);
                    if gone { Candidate::Skip } else { Candidate::Take }
                }
                _ => Candidate::NotCreature,
            }
        };
        let walked = match walk(branch, first, filter, zone, stored, x, &entries, contains, candidate) {
            Ok(w) => w,
            Err(why) => return Answer::NotModelled(why),
        };
        if let Some(index) = walked.write {
            match branch {
                Branch::Trigger => {
                    self.server.state_mut(object).handler_fields.insert(TRIGGER_WALK, index as u32);
                }
                Branch::Encounter => {
                    self.server.state_mut(object).handler_fields.insert(ENCOUNTER_WALK, index as u32);
                }
                Branch::AreaOfEffect => {
                    if let Some(Thing::AreaOfEffect(a)) = self.server.area.as_mut().and_then(|ar| ar.objects.get_mut(&ObjectId(object))) {
                        a.walk_index = index;
                    }
                }
            }
        }
        match walked.found {
            Some(id) => found(id),
            None => invalid,
        }
    }
}
