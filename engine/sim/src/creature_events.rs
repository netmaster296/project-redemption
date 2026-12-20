//! CSWSCreature::EventHandler in the simulation: tsl-events' lift
//! (`tsl_events::handlers::creature`) run over the simulation's creatures. `Runner::deliver`
//! hands every event for a creature here first; the kinds the simulation queues with data the
//! lift can read (a timed event's situation, a CScriptEvent, a destroy, an effect applied or
//! removed, a melee attack, a spell impact) run the standalone flow, the rest go on to `deliver`'s own
//! cases (AI event 19 with an effect: the simulation's on-hit delivery, not the game's impact
//! record).
//!
//! `SimCreature` is the standalone flow's `Host`. Its fields land where the simulation keeps them:
//! - the perception records in the perception state's `Records` (what
//! GetLastPerceived and the rest answer from; listen.rs and perception.rs)
//! - the dialogue event's speaker, listen number, argument and resref in `dialogue`'s object
//! (what listen.rs's GetLastSpeaker / GetListenPatternNumber answer from)
//! - the user-defined number, the spawned flag and the blocking door in the object's state
//! - the spell fields, the last attacker and any other offset in the combat round's
//! `creature_fields` (cast.rs and combat.rs read them there; the store is offset-keyed like
//! the game's object).
//!
//! Answers where the simulation has no model, chosen to keep what it did before the standalone flow ran:
//! the client's party holds every party member (OnNotice always runs), a spell-cast-at caster the
//! simulation doesn't have is taken as a creature (its id is kept, so the answer stays the
//! game's: cast.rs's rule), and a melee attack's record isn't known (the attack's type and mode
//! aren't written; the weapon that hit is OBJECT_INVALID).

use tsl_combat::CreatureField;
use tsl_events::handlers::{self, Call, Field, Host, NO_OBJECT, Query, Script, creature};
use tsl_nwscript::commands::INVALID;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::events::{Data, Event, Situation, kind as ai};
use crate::script::{Observer, Runner};

/// The simulation's data an event carried, for the calls that hand it on.
enum Carried {
    None,
    Situation(Box<Situation>),
    Effect(Box<tsl_rules::game_effect::GameEffect>),
    Impact(Box<tsl_combat::cast::Impact>),
}

/// Runs CSWSCreature::EventHandler for `event` (to a creature) when the simulation's data can be
/// read as the game's; otherwise hands the event back.
pub fn deliver(runner: &mut Runner, event: Event, observer: &mut dyn Observer) -> Option<Event> {
    let (data, record_known) = match (event.kind, &event.data) {
        (ai::TIMED_EVENT, Data::Situation(_)) => (handlers::Data::word(1), true),
        (ai::SIGNAL_EVENT, Data::Script(e)) => (handlers::Data::script(e.clone()), true),
        (ai::DESTROY_OBJECT, Data::Int(v)) => (handlers::Data::word(*v), true),
        (ai::DESTROY_OBJECT, Data::None) => (handlers::Data::none(), true),
        (ai::APPLY_EFFECT, Data::Effect(e)) => (handlers::Data { word: 1, script: None, words: vec![e.id as u32, (e.id >> 32) as u32, e.kind as u32] }, true),
        (ai::REMOVE_EFFECT, Data::Effect(e)) => (handlers::Data { word: 1, script: None, words: vec![e.id as u32, (e.id >> 32) as u32] }, true),
        // The attack's record isn't the simulation's (it keeps the attacker and the attack's
        // index): the lift sees a record of zeros.
        (ai::ON_MELEE_ATTACKED, Data::Attack(..)) => (handlers::Data::word(1), false),
        (ai::ON_MELEE_ATTACKED, Data::None) => (handlers::Data::none(), true),
        (ai::SPELL_IMPACT, Data::Impact(i)) => {
            let mut words = vec![0u32; 0xc];
            words[0] = i.spell;
            words[1] = i.caster;
            words[2] = i.target;
            words[3] = i.object;
            for (k, v) in i.position.iter().enumerate() {
                words[4 + k] = v.to_bits();
            }
            words[11] = i.cost as u32;
            (handlers::Data { word: 1, script: None, words }, true)
        }
        _ => return Some(event),
    };
    let carried = match event.data {
        Data::Situation(s) => Carried::Situation(s),
        Data::Effect(e) => Carried::Effect(e),
        Data::Impact(i) => Carried::Impact(i),
        _ => Carried::None,
    };
    let e = handlers::Event { kind: event.kind, caller: event.caller, data, day: event.day, time: event.time };
    let mut host = SimCreature { runner, observer, id: event.object, caller: event.caller, carried, record_known };
    creature::event_handler(&mut host, &e);
    None
}

/// The lift's view of the simulation (see the module's notes).
pub struct SimCreature<'a> {
    runner: &'a mut Runner,
    observer: &'a mut dyn Observer,
    id: u32,
    caller: u32,
    carried: Carried,
    /// The melee attack's record is the game's (false: the simulation's own).
    record_known: bool,
}

impl SimCreature<'_> {
    fn creature(&self) -> Option<&tsl_world::Creature> {
        self.runner.creature_of(self.id).map(|c| &c.data)
    }

    fn creature_mut(&mut self) -> Option<&mut tsl_world::Creature> {
        match self.runner.server.area.as_mut()?.objects.get_mut(&ObjectId(self.id)) {
            Some(Thing::Creature(c)) => Some(&mut c.data),
            _ => None,
        }
    }

    /// The creature's script in the slot at `offset`.
    fn script_index(offset: u16) -> Option<usize> {
        let i = offset.checked_sub(creature::script::slot(0))? as usize / 8;
        (i < 14 && offset.is_multiple_of(8)).then_some(i)
    }

    /// GetCurrentHitPoints(0): the current and bonus hit points, as the
    /// short the handler compares (create::body_bag reads them the same way).
    fn hit_points(&self) -> i16 {
        self.creature().map_or(0, |c| (c.object.current_hp as u16).wrapping_add(c.object.bonus_hp as u16) as i16)
    }

    /// CSWSCreature::GetDead: never a party member; else CSWSObject::GetDead
    /// : below -9 hit points for a creature whose is set (the stats' IsPC)
    /// below 1 for any other.
    fn dead(&self) -> bool {
        if self.runner.party_member(self.id) {
            return false;
        }
        let pc = self.creature().is_some_and(|c| c.stats.is_pc != 0);
        self.hit_points() < if pc { -9 } else { 1 }
    }

    /// appearance.2da's FadeDelayOnDeath for the creature's appearance, None when the
    /// row has no such cell (GetINTEntry's answer 0).
    fn fade_delay(&self) -> Option<i32> {
        let row = self.creature()?.stats.appearance_type as i32;
        tsl_world::rules::int_value(&self.runner.server.rules, tsl_world::rules::Table::Appearance, row, "FadeDelayOnDeath")
    }
}

impl Host for SimCreature<'_> {
    fn id(&self) -> u32 {
        self.id
    }

    fn get(&mut self, f: Field) -> u32 {
        use creature::field as c;
        use handlers::object as o;
        let id = self.id;
        match f {
            c::SPAWNED => self.runner.server.state(id).is_none_or(|s| s.spawned) as u32,
            o::DESTROYABLE => self.creature().map_or(0, |c| c.is_destroyable),
            c::IS_PC => self.creature().map_or(0, |c| c.stats.is_pc),
            c::PARTY_MEMBER => self.runner.party_member(id) as u32,
            _ => crate::combat::field(self.runner, id, CreatureField(f.offset, f.width)),
        }
    }

    fn set(&mut self, f: Field, value: u32) {
        use creature::field as c;
        use handlers::object as o;
        let id = self.id;
        let s = &mut self.runner.server;
        match f {
            c::PERCEIVED => s.state_mut(id).perception.records.perceived = value,
            c::HEARD => s.state_mut(id).perception.records.heard = value as i32,
            c::SEEN => s.state_mut(id).perception.records.seen = value as i32,
            c::INAUDIBLE => s.state_mut(id).perception.records.inaudible = value as i32,
            c::VANISHED => s.state_mut(id).perception.records.vanished = value as i32,
            o::LAST_SPEAKER => s.dialogue.object_mut(id).last_speaker = value,
            o::LISTEN_NUMBER => s.dialogue.object_mut(id).listen_number = value as i32,
            o::CONVERSATION_ARGUMENT => s.dialogue.object_mut(id).dialog_arg = value,
            o::USER_DEFINED_EVENT => s.state_mut(id).user_event = value as i32,
            c::BLOCKING_DOOR => s.state_mut(id).motion.blocking_door = value,
            o::LAST_ATTACK_TYPE | o::LAST_ATTACK_MODE if !self.record_known => {}
            _ => {
                let value = match f.width {
                    1 => value & 0xff,
                    2 => value & 0xffff,
                    _ => value,
                };
                crate::combat::set_field(self.runner, id, CreatureField(f.offset, f.width), value)
            }
        }
    }

    fn text(&mut self, offset: u16) -> Vec<u8> {
        match Self::script_index(offset) {
            Some(i) => self.creature().map(|c| c.scripts[i].clone()).unwrap_or_default(),
            None => Vec::new(),
        }
    }

    fn ask(&mut self, q: Query) -> u32 {
        let r = &*self.runner;
        let b = |v: bool| v as u32;
        match q {
            Query::OwnDead => b(self.dead()),
            Query::OwnHitPoints => self.hit_points() as u16 as u32,
            Query::IsCreature(c) => b(r.creature_of(c).is_some()),
            Query::IsEncounter(e) => b(r.is_encounter(e)),
            Query::IsPlayer(id) => {
                // Asked only by the blocked event (case 0x1f): say once (then at the 10th, 100th... time) why the controlled
                // creature's OnBlocked does not run, so a player who stands at a closed door sees the reason in the log.
                let player = crate::creature_ops::has_client(r, id);
                if player {
                    crate::action_log::note_keyed(
                        self.runner,
                        (id, 0x1f, "OnBlocked of the controlled creature"),
                        format!(
                            "the blocked event of {}: its OnBlocked script does not run, a client controls it; the door stays as it is until the player acts on it",
                            crate::action_log::who(self.runner, id)
                        ),
                    );
                }
                b(player)
            }
            Query::LookupType(id) => match r.thing(id) {
                Some(t) => crate::host::thing_kind(t) as u32,
                None if id != INVALID && r.object_kind(id).is_none() => creature::CREATURE_TYPE,
                None => r.object_kind(id).map_or(NO_OBJECT, u32::from),
            },
            Query::AreaOfEffectCreator(id) => match r.thing(id) {
                Some(Thing::AreaOfEffect(a)) => a.creator,
                _ => INVALID,
            },
            Query::InSameArea(id) => {
                let mine = r.thing(self.id).map(|t| t.object().area);
                b(r.thing(id).is_some_and(|t| crate::host::thing_kind(t) > 4 && Some(t.object().area) == mine))
            }
            Query::Position(id, i) => r.thing(id).map_or(0, |t| t.object().position()[i as usize % 3].to_bits()),
            Query::OwnFaction => self.creature().map_or(0, |c| c.stats.faction),
            Query::Faction(c) => r.creature_of(c).map_or(0, |c| c.data.stats.faction),
            Query::ItemInSlot(..) => INVALID,
            Query::InArea => b(r.thing(self.id).is_some()),
            // The client's party is the whole party (one client).
            Query::ClientPartyMember => 1,
            Query::FadeDelayFound => b(self.fade_delay().is_some()),
            Query::FadeDelay => self.fade_delay().unwrap_or(0) as u32,
            _ => 0,
        }
    }

    fn call(&mut self, c: Call) -> u32 {
        let id = self.id;
        match c {
            Call::SpawnInHeartbeatPerception => self.runner.ensure_spawned(id, self.observer),
            Call::RunSituation { object } => {
                if let Carried::Situation(s) = &self.carried {
                    let s = s.clone();
                    self.runner.run_situation(&s, object, self.observer);
                }
            }
            Call::RunScript { script: Script::Slot(slot), object } => {
                let Some(i) = Self::script_index(slot) else { return 0 };
                let Some(name) = self.creature().map(|c| c.scripts[i].clone()) else { return 0 };
                if slot == creature::script::ATTACKED {
                    // As combat.rs's fights hold it (a replay waits for the recording's run).
                    if !name.is_empty() {
                        self.runner.action_script(&name, object, self.observer);
                    }
                } else if slot == creature::script::DIALOGUE {
                    let outer = self.runner.server.dialogue.delivering;
                    self.runner.server.dialogue.delivering = Some(object);
                    self.runner.run_script(&name, object, self.observer);
                    self.runner.server.dialogue.delivering = outer;
                } else {
                    self.runner.run_script(&name, object, self.observer);
                }
            }
            Call::RunScript { script: Script::Data, object } => {
                if let Carried::Impact(i) = &self.carried {
                    let script = i.script.clone();
                    crate::cast::trace(|| format!("{object:#x} impact of {} at {:#x}: {}", i.spell, i.target, String::from_utf8_lossy(&i.script)));
                    self.runner.run_script(&script, object, self.observer);
                }
            }
            Call::RunScript { script: Script::Named(name), object } => {
                self.runner.run_script(name.as_bytes(), object, self.observer);
            }
            Call::SetScript { slot, text } => {
                if let Some(i) = Self::script_index(slot)
                    && let Some(c) = self.creature_mut()
                {
                    c.scripts[i] = text.as_bytes().to_vec();
                }
            }
            Call::ApplyEffect { .. } => {
                if let Carried::Effect(e) = &self.carried {
                    let e = (**e).clone();
                    crate::combat::apply_effect_event(self.runner, self.caller, id, e, self.observer);
                }
            }
            Call::RemoveEffectById(..) => {
                if let Carried::Effect(e) = &self.carried {
                    let e = (**e).clone();
                    crate::script_misc::remove_effect_event(self.runner, id, e, self.observer);
                }
            }
            Call::SetLastHostileActor(actor) => crate::combat::record_hostile_actor(self.runner, id, actor, self.observer),
            Call::CombatTarget { creature, target } => crate::combat::combat_state_versus(self.runner, creature, target, self.observer),
            Call::SetEffectSpellId(v) => crate::cast::set_effect_spell(self.runner, id, v as i32),
            Call::SetConversation(text) => {
                let o = self.runner.server.dialogue.object_mut(id);
                o.conversation_resref = text;
                o.listen_unknown = false;
            }
            Call::SetLastConversation(text) => self.runner.server.dialogue.last_conversation = text,
            Call::SetActionConversation(v) => self.runner.server.dialogue.action_conversation = v != 0,
            Call::ClearMatchedExpressionStrings => self.runner.server.dialogue.object_mut(id).matched.clear(),
            Call::AddMatchedExpressionString(text) => self.runner.server.dialogue.object_mut(id).matched.push(text),
            Call::SpawnBodyBag => {
                crate::create::body_bag(self.runner, id);
            }
            // CSWSCreature::RemoveFromArea(value), tsl-world's lift (creature_ops.rs): out of the
            // area's list, its perceivers told and their entries gone. A destroyed creature (0)
            // is no longer in its area (listen.rs skips it).
            Call::RemoveCreatureFromArea(value) => {
                if value == 0 {
                    self.runner.server.state_mut(id).destroy_event = true;
                }
                for why in crate::creature_ops::remove(self.runner, id, value) {
                    self.runner.server.warnings.push(format!("{id:#x}'s RemoveFromArea: {why}"));
                }
            }
            Call::RemoveFromEncounter { encounter, .. } => self.runner.encounter_creature_gone(encounter, self.observer),
            Call::SetFadeOutTime(value) => crate::client_update::set_fade(self.runner, id, tsl_objects::object::Fade::Out, value),
            Call::FadeMode(value) => crate::client_update::set_fade(self.runner, id, tsl_objects::object::Fade::F234, value),
            Call::CombatMode { creature, mode } => self.runner.excite(creature, mode as u8),
            Call::Delete => self.runner.destroy(id),
            _ => {}
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_slots_are_the_creature_s_fourteen() {
        assert_eq!(SimCreature::script_index(0x270), Some(0));
        assert_eq!(SimCreature::script_index(creature::script::DIALOGUE), Some(7));
        assert_eq!(SimCreature::script_index(creature::script::END_DIALOGUE), Some(13));
        assert_eq!(SimCreature::script_index(0x2e0), None);
        assert_eq!(SimCreature::script_index(0x1a8), None);
        assert_eq!(SimCreature::script_index(0x274), None);
    }
}
