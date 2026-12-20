//! Not modelled: CSWSObject::UpdateEffectList for doors and placeables (their effects' ticks), the
//! high-resolution timer RunActions is handed (the simulation's RunActions takes none), and a
//! trap trigger's found-by list.

use tsl_world::ObjectId;
use tsl_world::object_life::{Update, door, placeable, trigger};

use crate::area::Thing;
use crate::script::{Observer, Runner};

/// The simulation's side of an object's AI update.
struct SimUpdate<'a> {
    r: &'a mut Runner,
    observer: &'a mut dyn Observer,
    id: u32,
}

impl SimUpdate<'_> {
    fn thing(&mut self) -> Option<&mut Thing> {
        self.r.server.area.as_mut()?.objects.get_mut(&ObjectId(self.id))
    }
}

impl Update for SimUpdate<'_> {
    fn high_resolution_timer(&mut self) -> u64 {
        0
    }

    fn world_time(&mut self) -> (u32, u32) {
        self.r.server.clock.world_time().unwrap_or((0, 0))
    }

    /// SubtractWorldTimes' failure (a last heartbeat after now) leaves 0 here, as `since` does.
    fn subtract(&mut self, a: (u32, u32), b: (u32, u32)) -> (u32, u32) {
        self.r.server.clock.subtract(a, b).unwrap_or((0, 0))
    }

    fn run_script(&mut self, slot: usize) {
        let script = match self.thing() {
            Some(Thing::Door(d)) => d.scripts.get(slot).cloned(),
            Some(Thing::Trigger(t)) => t.scripts.get(slot).cloned(),
            Some(Thing::Placeable(p)) => p.scripts.get(slot).cloned(),
            _ => None,
        };
        if let Some(script) = script {
            self.r.run_script(&script, self.id, self.observer);
        }
    }

    fn is_dead(&mut self) -> bool {
        self.r.get_dead(self.id)
    }

    fn pc_level(&mut self) -> u8 {
        let Some(name) = tsl_nwscript::commands::globals::name_arg("G_PC_LEVEL") else { return 0 };
        self.r.server.globals.get(&name, tsl_nwscript::commands::globals::Kind::Number) as u8
    }

    fn update_effect_list(&mut self, now: (u32, u32)) {
        let clock = self.r.server.clock;
        let Some(st) = self.r.server.states.get_mut(&self.id) else { return };
        if st.looping_visual_deadlines.is_empty() {
            return;
        }
        let mut expired = Vec::new();
        st.looping_visual_deadlines.retain(|&(vis, other, deadline)| {
            if clock.compare(now, deadline) >= 0 {
                expired.push((vis, other));
                false
            } else {
                true
            }
        });
        if !expired.is_empty() {
            st.looping_visuals.retain(|&(vis, other, _)| !expired.contains(&(vis, other)));
        }
    }

    fn run_actions(&mut self, _: (u32, u32), _: u64) {
        let id = self.id;
        self.r.run_actions(id, self.observer);
    }

    fn animation(&mut self) -> u32 {
        self.thing().map_or(0, |t| t.object().animation)
    }

    fn set_animation(&mut self, animation: u32) {
        if let Some(t) = self.thing() {
            t.object_mut().set_animation(animation);
        }
    }

    fn last_heartbeat(&mut self) -> (u32, u32) {
        self.r.server.state(self.id).map_or((0, 0), |s| s.last_heartbeat)
    }

    fn set_last_heartbeat(&mut self, at: (u32, u32)) {
        self.r.server.state_mut(self.id).last_heartbeat = at;
    }

    fn pc_level_at_spawn(&mut self) -> u8 {
        match self.thing() {
            Some(Thing::Door(d)) => d.pc_level_at_spawn,
            Some(Thing::Placeable(p)) => p.pc_level_at_spawn,
            _ => 0,
        }
    }

    fn set_pc_level_at_spawn(&mut self, level: u8) {
        match self.thing() {
            Some(Thing::Door(d)) => d.pc_level_at_spawn = level,
            Some(Thing::Placeable(p)) => p.pc_level_at_spawn = level,
            _ => {}
        }
    }
}

impl trigger::TrapSight for SimUpdate<'_> {
    fn player_creature(&mut self) -> Option<(u32, u32)> {
        let controlled = self.r.server.party.controlled_creature();
        let c = self.r.creature_of(controlled).or_else(|| {
            let player = crate::dialogue::player_creature(self.r);
            self.r.creature_of(player)
        })?;
        Some((c.data.object.id.0, c.data.stats.faction))
    }

    fn reputation(&mut self, creature: u32) -> i32 {
        self.r.reputation(creature, self.id).unwrap_or(0)
    }

    fn is_trap(&mut self) -> bool {
        matches!(self.thing(), Some(Thing::Trigger(t)) if t.is_trap != 0)
    }

    /// the trap's flagged field (`State::trap_flagged`).
    fn shown(&mut self) -> bool {
        self.r.server.state(self.id).is_some_and(|s| s.trap_flagged)
    }

    fn faction(&mut self) -> u32 {
        match self.thing() {
            Some(Thing::Trigger(t)) => t.faction,
            _ => 0,
        }
    }

    fn found_by(&mut self, who: u32) -> bool {
        let Some(s) = self.r.server.state(self.id) else { return false };
        if s.trap_found_by.contains(&who) {
            return true;
        }
        let party = &self.r.server.party;
        if party.creatures.contains(&who) || party.client_slots.contains(&who) {
            return party
                .creatures
                .iter()
                .chain(party.client_slots.iter())
                .any(|pm| s.trap_found_by.contains(pm));
        }
        false
    }
}

impl Runner {
    /// CSWSDoor::AIUpdate: object_life's lift.
    pub fn door_ai_update(&mut self, id: u32, observer: &mut dyn Observer) {
        door::ai_update(&mut SimUpdate { r: self, observer, id });
    }

    /// CSWSTrigger::AIUpdate: object_life's lift.
    pub fn trigger_ai_update(&mut self, id: u32, observer: &mut dyn Observer) {
        trigger::ai_update(&mut SimUpdate { r: self, observer, id });
    }

    /// CSWSPlaceable::AIUpdate: object_life's lift.
    pub fn placeable_ai_update(&mut self, id: u32, observer: &mut dyn Observer) {
        placeable::ai_update(&mut SimUpdate { r: self, observer, id });
    }
}
