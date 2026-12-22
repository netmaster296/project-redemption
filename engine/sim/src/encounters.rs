//! Encounters in the simulation: tsl-encounter's lifts of CSWSEncounter over
//! the area's objects. An encounter starts when a hostile creature enters its shape (the enter
//! event the creature's move posts, `subarea`), picks its creatures, and AIUpdate puts one
//! from the spawn list into the area each frame, near a spawn point or out of the players'
//! sight; a dead creature counts it down (`creature_events`), the last one's death turns the
//! encounter off until its reset time has passed.
//!
//! `Runner::encounters` turns it on: off, the encounters stay out of the AI lists as the
//! recorded replays were calibrated.
//!
//! CSWSArea::ComputeNonVisibleLocation and CountVisibleToPlayers are
//! tsl-walkmesh's area_queries.rs
//! `non_visible_location` gives them the area. The area's GetFirstObjectInArea walk index
//! CountVisibleToPlayers advances isn't kept.

use tsl_combat::CreatureField;
use tsl_encounter::life::{self, Freed, Life};
use tsl_encounter::{Declined, Env, Runtime};
use tsl_walkmesh::{Vec3, Walker};
use tsl_world::{Encounter, NoTalk, ObjectId};

use crate::area::Thing;
use crate::events::{self, Data, ScriptEvent};
use crate::script::{Observer, Runner};
use crate::server::SimArea;

const INVALID: u32 = 0x7f00_0000;

/// A creature's : the encounter that made it.
pub const CREATURE_ENCOUNTER: CreatureField = CreatureField(0x1148, 4);

/// Adds an encounter to the server's AI lists at level 0 if not already registered
/// (CSWSEncounter's constructor AddObject). Safe to call repeatedly across module reloads.
fn ensure_encounter_ai(ai: &mut crate::events::AiLists, id: u32) {
    if !ai.levels.contains_key(&id) {
        ai.add(id, 0);
    }
}

/// Registers every `Thing::Encounter` in `objects` into `ai` in ascending id order.
fn register_area_encounters(ai: &mut crate::events::AiLists, objects: &std::collections::HashMap<ObjectId, Thing>) {
    let mut ids: Vec<u32> = objects
        .iter()
        .filter(|(_, t)| matches!(t, Thing::Encounter(_)))
        .map(|(id, _)| id.0)
        .collect();
    ids.sort_unstable();
    for id in ids {
        ensure_encounter_ai(ai, id);
    }
}

impl Runner {
    /// Turns the encounters on: each joins the AI lists at level 0 (the constructor's
    /// AddObject), which makes its AIUpdate run.
    pub fn enable_encounters(&mut self) {
        self.encounters = true;
        if let Some(a) = self.server.area.as_ref() {
            register_area_encounters(&mut self.server.ai, &a.objects);
        }
    }

    /// CSWSEncounter::AIUpdate.
    pub fn encounter_ai_update(&mut self, id: u32, observer: &mut dyn Observer) {
        if !self.encounters {
            return;
        }
        self.with_encounter(id, observer, |e, rt, env| tsl_encounter::ai_update(e, rt, env));
    }

    /// CSWSEncounter::SpawnIfAppropriate(active): SetEncounterActive's call.
    pub fn encounter_set_active(&mut self, id: u32, active: u32, observer: &mut dyn Observer) {
        if self.encounters {
            ensure_encounter_ai(&mut self.server.ai, id);
        }
        self.with_encounter(id, observer, |e, rt, env| tsl_encounter::spawn_if_appropriate(e, rt, env, active));
    }

    /// : a creature entered the shape.
    pub fn encounter_entered(&mut self, id: u32, creature: u32, observer: &mut dyn Observer) {
        if !self.encounters {
            return;
        }
        ensure_encounter_ai(&mut self.server.ai, id);
        self.with_encounter(id, observer, |e, rt, env| tsl_encounter::try_start(e, rt, env, creature));
    }

    /// : someone left the shape.
    pub fn encounter_exited(&mut self, id: u32, observer: &mut dyn Observer) {
        if !self.encounters {
            return;
        }
        self.with_encounter(id, observer, |e, rt, env| {
            tsl_encounter::scan(e, rt, env, INVALID);
            Ok(())
        });
    }

    /// CSWSEncounter::RemoveFromActiveCreatureCount(rating, 0): one of its creatures is gone.
    pub fn encounter_creature_gone(&mut self, id: u32, observer: &mut dyn Observer) {
        if !self.encounters {
            return;
        }
        self.with_encounter(id, observer, |e, rt, env| tsl_encounter::remove_from_active(e, rt, env, 0));
    }

    /// CSWSEncounter::RemoveFromActiveCreatureCount(rating, 1): one of its creatures left it
    /// (AIActionEncounterCreatureDestroySelf's; tsl-actions' object_ai.rs).
    pub fn encounter_creature_leaves(&mut self, id: u32, observer: &mut dyn Observer) {
        if !self.encounters {
            return;
        }
        self.with_encounter(id, observer, |e, rt, env| tsl_encounter::remove_from_active(e, rt, env, 1));
    }

    /// CSWSEncounter::RemoveFromArea: the encounter leaves the area's lists and keeps no position.
    /// It stays an object the server holds (a `Thing` of the area) until it is destroyed.
    pub fn encounter_leaves_area(&mut self, id: u32) {
        let mut env = SimLife::new(self, id);
        life::remove_from_area(&mut env);
        env.finish();
    }

    /// CSWSEncounter::AddToArea(area, x, y, z, flag) for an encounter the server holds.
    pub fn encounter_joins_area(&mut self, id: u32, at: [f32; 3], flag: u32) -> Result<(), Declined> {
        let Some(area) = self.server.area.as_ref().map(|a| a.header.id.0) else { return Ok(()) };
        let mut env = SimLife::new(self, id);
        let done = life::add_to_area(&mut env, area, at, flag);
        env.finish();
        done
    }

    /// CSWSEncounter::~CSWSEncounter: out of the area, the AI lists and the tag table, its lists
    /// given back; the object is gone from the server.
    pub fn destroy_encounter(&mut self, id: u32) -> Vec<Freed> {
        let Some(Thing::Encounter(e)) = self.server.area.as_ref().and_then(|a| a.objects.get(&ObjectId(id))) else { return Vec::new() };
        let mut e = (**e).clone();
        let mut rt = self.server.state_mut(id).encounter.take().unwrap_or_else(|| Runtime::new(&e));
        let mut env = SimLife::new(self, id);
        life::destroy(&mut e, &mut rt, &mut env);
        let freed = std::mem::take(&mut env.freed);
        env.finish();
        if let Some(a) = self.server.area.as_mut() {
            a.objects.remove(&ObjectId(id));
        }
        self.server.states.remove(&id);
        freed
    }

    /// Whether the id is an encounter of the area.
    pub fn is_encounter(&self, id: u32) -> bool {
        matches!(self.thing(id), Some(Thing::Encounter(_)))
    }

    /// Runs `f` on a copy of the encounter, its running fields and an `Env` over the area, then
    /// puts both back. A lift that declines is counted as not
    /// modelled.
    fn with_encounter(&mut self, id: u32, observer: &mut dyn Observer, f: impl FnOnce(&mut Encounter, &mut Runtime, &mut SimEnv) -> Result<(), Declined>) {
        let Some(Thing::Encounter(e)) = self.server.area.as_ref().and_then(|a| a.objects.get(&ObjectId(id))) else { return };
        let mut e = (**e).clone();
        let mut rt = self.server.state_mut(id).encounter.take().unwrap_or_else(|| Runtime::new(&e));
        let records = self.server.state(id).map(|s| (s.records.entering, s.records.exiting));
        if let Some((entering, exiting)) = records {
            if entering != INVALID {
                e.last_entered = entering;
            }
            if exiting != INVALID {
                e.last_left = exiting;
            }
        }
        let result = {
            let mut env = SimEnv { r: self, observer, id, pending: Vec::new() };
            f(&mut e, &mut rt, &mut env)
        };
        if let Err(Declined(why)) = result {
            self.not_modelled(&format!("encounter: {why}"));
        }
        self.server.state_mut(id).encounter = Some(rt);
        if let Some(Thing::Encounter(slot)) = self.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
            **slot = e;
        }
    }
}

/// tsl-encounter's `Env` over the simulation.
struct SimEnv<'a> {
    r: &'a mut Runner,
    observer: &'a mut dyn Observer,
    id: u32,
    /// Creatures made and not yet in the area.
    pending: Vec<tsl_world::Creature>,
}

impl SimEnv<'_> {
    fn area(&self) -> Option<&SimArea> {
        self.r.server.area.as_ref()
    }

    fn pending_walker(&self, creature: u32) -> Option<Walker> {
        let c = self.pending.iter().find(|c| c.object.id.0 == creature)?;
        Some(crate::place::walker(c, &self.r.server.rules))
    }
}

impl Env for SimEnv<'_> {
    fn rand(&mut self) -> i32 {
        let (next, r) = tsl_nwscript::commands::random::rand_step(self.r.server.rand_seed);
        self.r.server.rand_seed = next;
        r
    }

    fn world_time(&mut self) -> (u32, u32) {
        self.r.server.clock.world_time().unwrap_or((0, 0))
    }

    fn subtract(&mut self, a: (u32, u32), b: (u32, u32)) -> (u32, u32) {
        self.r.server.clock.subtract(a, b).unwrap_or((0, 0))
    }

    fn post_signal(&mut self, kind: u16) {
        let mut event = ScriptEvent::new(kind);
        event.objects = vec![self.id];
        let s = &mut self.r.server;
        s.events.add_delta(&s.clock, 0, 0, self.id, self.id, events::kind::SIGNAL_EVENT, Data::Script(event));
    }

    fn run_actions(&mut self, _now: (u32, u32)) {
        self.r.run_actions(self.id, self.observer);
    }

    fn in_area(&mut self) -> bool {
        self.area().is_some()
    }

    fn area_len(&mut self) -> usize {
        self.area().map_or(0, |a| a.list.len())
    }

    fn area_object(&mut self, index: usize) -> u32 {
        self.area().and_then(|a| a.list.get(index)).map_or(INVALID, |o| o.0)
    }

    fn first_by_x(&mut self, x: f32) -> Option<usize> {
        tsl_walkmesh::first_object_by_x(self.area()?, x)
    }

    fn area_players(&mut self) -> i32 {
        self.r.server.party.creatures.len() as i32
    }

    fn creature_position(&mut self, id: u32) -> Option<[f32; 3]> {
        self.r.creature_of(id).map(|c| c.data.object.position())
    }

    /// GetAIStateReputation(creature, encounter): the encounter's reputation towards the
    /// creature in its bands (50 when it is not known).
    fn standing(&mut self, creature: u32) -> u8 {
        let r = self.r.reputation(self.id, creature).unwrap_or(0x32);
        if r >= 0x5a {
            1
        } else if r <= 0xa {
            2
        } else {
            0
        }
    }

    fn is_dead(&mut self, creature: u32) -> bool {
        self.r.get_dead(creature)
    }

    fn is_player(&mut self, creature: u32) -> bool {
        self.r.creature_of(creature).is_some_and(|c| c.data.stats.is_pc != 0)
    }

    fn party_member(&mut self, id: u32) -> Option<bool> {
        Some(self.r.party_member(id))
    }

    fn create(&mut self, resref: &[u8; 16]) -> Option<u32> {
        self.r.server.rules.pc_level = crate::creature_stats::rules_server(self.r).pc_level;
        self.r.server.sync_effect_counter();
        let s = &mut self.r.server;
        let talk = s.talk_table();
        let talk_ref: &dyn tsl_world::loc::Talk = match &talk {
            Some(t) => &**t,
            None => &NoTalk,
        };
        let (made, _) = tsl_world::git::create_creature(resref, &mut s.ids, &s.resman, talk_ref, &s.rules);
        s.sync_effect_counter();
        let c = made?;
        let id = c.object.id.0;
        s.spawned_templates.insert(id, *resref);
        self.pending.push(c);
        Some(id)
    }

    /// The creature's is set when it joins the area (`add_to_area`).
    fn bind(&mut self, _creature: u32) {}

    fn discard(&mut self, creature: u32) {
        self.pending.retain(|c| c.object.id.0 != creature);
    }

    fn safe_location(&mut self, creature: u32, point: [f32; 3], range: f32, out: &mut [f32; 3]) -> u32 {
        *out = point;
        let (Some(walker), Some(area)) = (self.pending_walker(creature), self.area()) else { return 0 };
        match area.compute_safe_location(point, range, &walker, false) {
            Ok(Some(found)) => {
                *out = found;
                1
            }
            _ => 0,
        }
    }

    fn non_visible_location(&mut self, creature: u32, near: [f32; 3], _range: f32, out: &mut [f32; 3]) -> u32 {
        let (Some(walker), Some(area)) = (self.pending_walker(creature), self.area()) else { return 0 };
        let (area_id, controlled) = (self.r.server.area_id(), self.r.server.party.controlled_creature());
        non_visible_location(area, area_id, controlled, &walker, near, out)
    }

    fn height(&mut self, point: [f32; 3]) -> f32 {
        match self.area() {
            Some(a) => tsl_walkmesh::compute_height(&a.walkmesh, point, true, None).map_or(point[2], |(z, _)| z),
            None => point[2],
        }
    }

    fn add_to_area(&mut self, creature: u32, at: [f32; 3]) {
        let Some(i) = self.pending.iter().position(|c| c.object.id.0 == creature) else { return };
        let mut c = self.pending.remove(i);
        // CSWSEncounter::SpawnCreatureFromSpawnList: bind ( = this encounter
        // IsPC = 0) BEFORE AddToArea(area, x, y, z, 0, 0) so OnEnter/OnSpawn scripts see
        // GetIsEncounterCreature == 1 immediately.
        c.stats.is_pc = 0;
        let encounter_id = self.id;
        for why in crate::creature_ops::place_new_with(self.r, c, at, 0, 0, |r, id| {
            crate::combat::set_field(r, id, CREATURE_ENCOUNTER, encounter_id);
        }) {
            self.r.server.warnings.push(format!("the spawn {creature:#x}'s AddToArea: {why}"));
        }
    }

    fn set_ai_level(&mut self, creature: u32, level: u32) {
        self.r.server.ai.set_level(creature, level as usize);
    }

    fn set_orientation(&mut self, creature: u32, direction: [f32; 3]) {
        if let Some(Thing::Creature(c)) = self.r.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(creature))) {
            c.data.object.set_orientation(direction.map(f32::to_bits));
        }
    }
}

/// tsl-encounter's `Life` over the simulation's area.
struct SimLife<'a> {
    r: &'a mut Runner,
    id: u32,
    /// The area the encounter is in.
    area: Option<u32>,
    freed: Vec<Freed>,
}

impl<'a> SimLife<'a> {
    fn new(r: &'a mut Runner, id: u32) -> SimLife<'a> {
        let area = match r.server.area.as_ref().and_then(|a| a.objects.get(&ObjectId(id))) {
            Some(Thing::Encounter(e)) if e.object.area.0 != INVALID && e.object.area.0 != 0 => Some(e.object.area.0),
            _ => None,
        };
        SimLife { r, id, area, freed: Vec::new() }
    }

    /// The object's area field, as the calls left it.
    fn finish(self) {
        let area = self.area.unwrap_or(INVALID);
        if let Some(Thing::Encounter(e)) = self.r.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(self.id))) {
            e.object.area = ObjectId(area);
        }
    }
}

impl Life for SimLife<'_> {
    fn area(&mut self) -> Option<u32> {
        self.area
    }

    fn area_removes(&mut self, _: u32) {
        let id = ObjectId(self.id);
        if let Some(a) = self.r.server.area.as_mut() {
            a.list.retain(|&o| o != id);
        }
    }

    fn subareas_remove(&mut self, _: u32) {
        let id = ObjectId(self.id);
        if let Some(a) = self.r.server.area.as_mut() {
            a.subareas.retain(|&o| o != id);
        }
    }

    fn set_area(&mut self, area: Option<u32>) {
        self.area = area;
    }

    fn set_position(&mut self, at: [f32; 3], _: u32, _: u32, _: u32) {
        if let Some(Thing::Encounter(e)) = self.r.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(self.id))) {
            e.object.set_position(at.map(f32::to_bits), false);
        }
    }

    fn area_adds(&mut self, _: u32, _: u32) {
        let id = ObjectId(self.id);
        if let Some(a) = self.r.server.area.as_mut() {
            a.add_to_list(id);
        }
    }

    fn subareas_append(&mut self, _: u32) {
        let id = ObjectId(self.id);
        if let Some(a) = self.r.server.area.as_mut() {
            a.subareas.push(id);
        }
    }

    fn ai_remove(&mut self) {
        self.r.server.ai.remove(self.id);
    }

    fn module(&mut self) -> bool {
        true
    }

    fn lookup_remove(&mut self) {
        self.r.server.module.tags.remove(self.id);
    }

    fn free(&mut self, what: Freed) {
        self.freed.push(what);
    }
}

/// CSWSArea::ComputeNonVisibleLocation(near, walker, 0, out) over the simulated
/// area: tsl-walkmesh's lift, the players being the creature the player controls.
pub fn non_visible_location(area: &SimArea, area_id: u32, controlled: u32, walker: &Walker, near: Vec3, out: &mut Vec3) -> u32 {
    let players = SimPlayers { area, area_id, controlled };
    match tsl_walkmesh::area_queries::compute_non_visible_location(&area.walkmesh, area, &players, near, Some(walker)) {
        Ok(found) => {
            if let Some(at) = found.out {
                *out = at;
            }
            u32::from(found.found)
        }
        Err(_) => {
            *out = [-1.0; 3];
            0
        }
    }
}

/// What CountVisibleToPlayers reads of the simulated area.
struct SimPlayers<'a> {
    area: &'a SimArea,
    area_id: u32,
    /// CServerExoApp::GetClientObjectByObjectId matches the player's game object: the
    /// controlled creature.
    controlled: u32,
}

impl tsl_walkmesh::area_queries::Players for SimPlayers<'_> {
    fn area_id(&self) -> u32 {
        self.area_id
    }

    fn creature_position(&self, id: u32) -> Option<Vec3> {
        match self.area.objects.get(&ObjectId(id))? {
            Thing::Creature(c) => Some(c.data.object.position()),
            _ => None,
        }
    }

    fn player_object(&self, id: u32) -> bool {
        id != INVALID && id == self.controlled
    }

    fn clear_line_of_sight(&self, from: Vec3, to: Vec3) -> tsl_walkmesh::Checked<bool> {
        Ok(tsl_walkmesh::clear_line_of_sight_whole(&self.area.walkmesh, self.area, from, to, Vec::new(), None, false)?.clear)
    }
}

#[cfg(test)]
mod encounter_registration_tests {
    use std::collections::HashMap;

    use crate::events::AiLists;
    use tsl_world::NoRules;

    use super::*;

    #[test]
    fn encounters_reregister_into_ai_after_fresh_area_reset() {
        let mut objects = HashMap::new();
        objects.insert(ObjectId(55), Thing::Encounter(Box::new(Encounter::new(ObjectId(55), &NoRules))));
        objects.insert(ObjectId(42), Thing::Encounter(Box::new(Encounter::new(ObjectId(42), &NoRules))));

        let mut ai = AiLists::default();
        register_area_encounters(&mut ai, &objects);
        assert_eq!(ai.levels.get(&42), Some(&0));
        assert_eq!(ai.levels.get(&55), Some(&0));
        assert_eq!(ai.lists[0], vec![42, 55]);

        // Re-registering does not duplicate entries already in `ai`.
        register_area_encounters(&mut ai, &objects);
        assert_eq!(ai.lists[0], vec![42, 55]);

        // Simulate module transition rebuilding `server.ai` cleanly.
        ai = AiLists::default();
        assert!(!ai.levels.contains_key(&42));
        register_area_encounters(&mut ai, &objects);
        assert_eq!(ai.lists[0], vec![42, 55]);

        // Defensive path: entering or activating an encounter missing from `ai` registers it once.
        ai = AiLists::default();
        ensure_encounter_ai(&mut ai, 42);
        ensure_encounter_ai(&mut ai, 42);
        assert_eq!(ai.lists[0], vec![42]);
    }
}
