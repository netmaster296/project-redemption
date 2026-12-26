//! The mine actions (tsl-actions' `mines`: AIActionFlagMine, AIActionExamineMine
//! AIActionDisarmMine, AIActionRecoverMine, AIActionSetMine; "Mines") over the
//! simulation: `MineWorld` for [`SimInteract`] and the mine handlers' calls.
//!
//! - The traps are tsl-world's: a trigger's IsTrap, TrapType, disarm DC (
//! `disarm_dc_mod`), creator and SetByPlayerParty; a door's and placeable's TrapFlag, TrapType
//! and DisarmDC. The "flagged" mark and a trapped door's or placeable's trigger are tsl-sim's
//! (`State::trap_flagged`, `State::trap_trigger`).
//! - An area's list of mines is the area's `State::mines`, made the first time
//! it is asked for from the area's trap triggers in load order (LoadTriggers appends each one
//! with IsTrap after AddToArea).
//! - traps.2da through tsl-world's rules (GetINTEntry writes the column's default, or 0); the
//! difficulty is the rules' (the client options' +4).
//! - A recovered mine's item: the constructor's id from the module's counter, LoadFromTemplate
//! then tsl-items' AddItem and SetPossessor (the party's repository for a party member, as
//! gives it).
//! - A laid mine: a tsl-world `Trigger` made with the next id, its fields, creator (
//! SetByPlayerParty for the player or a party member), place and four corners (
//! 2 m round its position, each at ComputeHeight's height, its z where that is 0), then into
//! the area (the objects, the list, the subareas).
//!
//! Not modelled: the client's side (the examine window, the sound set's sound, the timing bar
//! the broadcasts), SetFadeOutTime
//! ClearActivities, the stealth effects removes (its loop starts at a stats index the
//! simulation doesn't hold), the trigger's, and the XP.

use std::collections::HashMap;

use tsl_actions::interact::{Call, Checked, Decline, INVALID, TrapOn};
use tsl_actions::mines::{MineWorld, Trap};
use tsl_world::loc::{NoTalk, Talk};
use tsl_world::rules::Table;
use tsl_world::trigger::Trigger;
use tsl_world::{Item, ObjectId};

use crate::area::Thing;
use crate::interact::SimInteract;
use crate::items::{Repo, SimItems};
use crate::script::Runner;

/// The script slots the trap's script goes to (OnTrapTriggered): a trigger's 4.
const TRIGGER_TRAP_SCRIPT: usize = 4;
const DOOR_TRAP_SCRIPT: usize = 9;
const PLACEABLE_TRAP_SCRIPT: usize = 10;

/// What the mine handlers make before it is in the area: the items and triggers constructed.
#[derive(Default)]
pub struct Made {
    pub items: HashMap<u32, Item>,
    pub triggers: HashMap<u32, Trigger>,
}

impl Runner {
    /// CSWSArea::GetPlayerCanSetMines on `id`'s area (None: the simulation can't answer).
    pub fn player_can_set_mines(&mut self, id: u32) -> Option<bool> {
        self.with_adders(id, |w| tsl_actions::adders::AdderWorld::player_can_set_mines(w, id))
    }

    /// The actor's area's list of mines/traps, seeded from trap triggers plus
    /// trapped doors and placeables on first access.
    pub(crate) fn area_mines_mut(&mut self) -> Option<&mut Vec<u32>> {
        let area = self.server.area.as_ref()?;
        let id = area.header.id.0;
        if self.server.state(id).is_none_or(|s| s.mines.is_none()) {
            let traps: Vec<u32> = area
                .list
                .iter()
                .filter(|o| match area.objects.get(o) {
                    Some(Thing::Trigger(t)) => t.is_trap != 0,
                    Some(Thing::Door(d)) => d.trap_flag != 0,
                    Some(Thing::Placeable(p)) => p.trap_flag != 0,
                    _ => false,
                })
                .map(|o| o.0)
                .collect();
            self.server.state_mut(id).mines = Some(traps);
        }
        self.server.state_mut(id).mines.as_mut()
    }

    /// CSWPartyTable::GetIsMember: one of the party's member creatures (not the PC).
    fn is_member(&self, id: u32) -> bool {
        self.server.party.creatures.iter().skip(1).any(|&c| c == id)
    }
}

/// The trap fields `TrapOn` names on a door's or placeable's object.
fn trap_of(thing: &Thing) -> Option<Trap> {
    Some(match thing {
        Thing::Trigger(t) => Trap {
            on: TrapOn::Trigger,
            flag: t.is_trap,
            trap_type: t.trap_type,
            disarm_dc: t.disarm_dc_mod as i32,
            creator: t.creator,
            set_by_party: t.set_by_player_party,
        },
        Thing::Door(d) => Trap { on: TrapOn::Door, flag: d.trap_flag, trap_type: d.trap_type, disarm_dc: d.disarm_dc as i32, creator: INVALID, set_by_party: 0 },
        Thing::Placeable(p) => Trap { on: TrapOn::Placeable, flag: p.trap_flag, trap_type: p.trap_type, disarm_dc: p.disarm_dc as i32, creator: INVALID, set_by_party: 0 },
        _ => return None,
    })
}

impl MineWorld for SimInteract<'_> {
    fn difficulty(&mut self) -> Checked<u8> {
        Ok(tsl_world::rules::Rules::difficulty(&self.runner.server.rules))
    }

    fn trap(&mut self, id: u32) -> Checked<Option<Trap>> {
        Ok(self.runner.thing(id).and_then(trap_of))
    }

    fn is_party_member(&mut self, id: u32) -> Checked<bool> {
        Ok(self.runner.is_member(id))
    }

    fn area_mines(&mut self) -> Checked<Option<Vec<u32>>> {
        Ok(self.runner.area_mines_mut().cloned())
    }

    fn item_exists(&mut self, item: u32) -> Checked<bool> {
        Ok(crate::host::find_item(&self.runner.server, item).is_some() || self.made.items.contains_key(&item))
    }

    fn active_property_subtype(&mut self, item: u32) -> Checked<u16> {
        // GetActiveProperty(0): the first of the item's active properties.
        let i = crate::host::find_item(&self.runner.server, item).ok_or(Decline)?;
        Ok(i.properties[0].first().ok_or(Decline)?.subtype)
    }

    fn trap_int(&mut self, row: u32, column: &str) -> Checked<i32> {
        Ok(tsl_world::rules::int_or(&self.runner.server.rules, Table::Traps, row as i32, column, 0))
    }

    fn trap_string(&mut self, row: u32, column: &str) -> Checked<(bool, Vec<u8>)> {
        let (text, found) = tsl_world::rules::string_or(&self.runner.server.rules, Table::Traps, row as i32, column, b"");
        Ok((found, text))
    }

    fn construct_item(&mut self) -> Checked<u32> {
        let id = self.runner.server.ids.allocate(false);
        let mut item = Item::new(id);
        // CSWSItem's constructor: droppable and pickpocketable.
        item.flags = tsl_items::flags::DROPABLE | tsl_items::flags::PICKPOCKETABLE;
        self.made.items.insert(id.0, item);
        Ok(id.0)
    }

    fn add_item(&mut self, id: u32, item: u32) -> Checked<(bool, bool)> {
        let it = self.made.items.remove(&item).ok_or(Decline)?;
        let repo = if self.runner.party_member(id) { Repo::Party } else { Repo::Creature(id) };
        let mut items = SimItems::new(&mut *self.runner);
        items.adopt(it);
        let mut slot = Some(item);
        let answer = tsl_items::acquire::add_item(&mut items, repo, &mut slot, 1, 0, true).map_err(|_| Decline)?;
        if let Some(left) = items.release(item) {
            self.made.items.insert(item, left);
        }
        Ok((answer != 0, slot.is_some()))
    }

    fn construct_trigger(&mut self) -> Checked<u32> {
        let id = self.runner.server.ids.allocate(false);
        self.made.triggers.insert(id.0, Trigger::new(id));
        Ok(id.0)
    }

    fn module_id(&mut self) -> Checked<u32> {
        Ok(self.runner.server.module.id)
    }
}

/// The new trigger (made and not yet in the area), or one in the area.
fn trigger_mut<'a>(w: &'a mut SimInteract<'_>, id: u32) -> Option<&'a mut Trigger> {
    if w.made.triggers.contains_key(&id) {
        return w.made.triggers.get_mut(&id);
    }
    match w.runner.server.area.as_mut()?.objects.get_mut(&ObjectId(id))? {
        Thing::Trigger(t) => Some(t),
        _ => None,
    }
}

/// The mine handlers' calls on the simulation.
pub(crate) fn call(w: &mut SimInteract<'_>, call: Call) -> Checked<()> {
    match call {
        Call::EventAfter { ms, caller, object, kind, script } => {
            let data = match script {
                Some(e) => crate::events::Data::Script(crate::events::ScriptEvent { kind: e.kind, integers: e.integers, strings: e.strings, objects: e.objects, ..Default::default() }),
                None => crate::events::Data::None,
            };
            let s = &mut w.runner.server;
            s.events.add_delta(&s.clock, 0, ms, caller, object, kind, data);
        }
        Call::SetTrapFlagged { target, .. } => w.runner.server.state_mut(target).trap_flagged = true,
        Call::AreaMineRemoved { id } => {
            let list = w.runner.area_mines_mut().ok_or(Decline)?;
            if let Some(at) = list.iter().position(|&o| o == id) {
                list.remove(at);
            }
        }
        Call::AreaMineAdded { id } => w.runner.area_mines_mut().ok_or(Decline)?.push(id),
        Call::LoadItemTemplate { item, resref } => {
            let mut it = w.made.items.remove(&item).ok_or(Decline)?;
            let mut name = [0u8; 16];
            for (slot, b) in name.iter_mut().zip(&resref) {
                *slot = b.to_ascii_lowercase();
            }
            let talk = crate::dialogue::talk_table(w.runner);
            let talk: &dyn Talk = match &talk {
                Some(t) => &**t,
                None => &NoTalk,
            };
            let s = &mut w.runner.server;
            let (loaded, made) = tsl_world::git::load_item_template(&mut it, &name, &mut s.ids, &s.resman, talk, &s.rules);
            if loaded {
                s.module.tags.add(&it.object.tag, item);
                let mut tags = Vec::new();
                crate::items::collect_tags(&it.contents, &mut tags);
                for (inner, tag) in tags {
                    if made.iter().any(|c| c.kept && c.id.0 == inner) {
                        s.module.tags.add(&tag, inner);
                    }
                }
            }
            w.made.items.insert(item, it);
        }
        Call::SetPossessor { item, possessor } => {
            let mut items = SimItems::new(&mut *w.runner);
            tsl_items::acquire::set_possessor(&mut items, item, possessor, 1, 1, INVALID).map_err(|_| Decline)?;
        }
        Call::GiveXpOneOf { .. } => {}
        Call::TriggerCreator { trigger, creator } => {
            // (tsl-actions' trigger_creator).
            let player = crate::dialogue::player_creature(w.runner);
            let (creator, by_party) = tsl_actions::interact::trigger_creator(creator, player, |c| w.runner.is_member(c));
            let t = trigger_mut(w, trigger).ok_or(Decline)?;
            t.creator = creator;
            t.set_by_player_party = by_party;
        }
        Call::TriggerFields { trigger, fields } => {
            let t = trigger_mut(w, trigger).ok_or(Decline)?;
            t.trap_type = fields.trap_type;
            if let Some(script) = fields.script {
                t.scripts[TRIGGER_TRAP_SCRIPT] = script;
            }
            if let Some(dc) = fields.detect_dc {
                t.detect_dc_mod = dc as u32;
            }
            if let Some(dc) = fields.disarm_dc {
                t.disarm_dc_mod = dc as u32;
            }
            t.is_trap = fields.is_trap;
            t.trap_detectable = fields.detectable;
            t.trap_disarmable = fields.disarmable;
            t.faction = fields.faction;
            if let Some(owner) = fields.owner {
                t.owner_demolitions = owner as u32;
            }
            t.loc_name.strref = fields.name as u32;
        }
        Call::PlaceTrigger { trigger, position } => {
            trigger_mut(w, trigger).ok_or(Decline)?.object.set_position(position.map(f32::to_bits), false);
        }
        Call::TriggerGeometry { trigger, size } => {
            let at = trigger_mut(w, trigger).ok_or(Decline)?.object.position();
            let corners = [[at[0] - size, at[1] + size], [at[0] - size, at[1] - size], [at[0] + size, at[1] - size], [at[0] + size, at[1] + size]];
            let points: Vec<[u32; 3]> = corners
                .iter()
                .map(|&[x, y]| {
                    // The corner array is zeroed before ComputeHeight reads it: z 0.
                    let h = w.runner.compute_height([x, y, 0.0]);
                    // `fcomp 0.0`: a height of 0 (or no room under the corner) takes the trigger's z.
                    let z = if h == 0.0 { at[2] } else { h };
                    [x.to_bits(), y.to_bits(), z.to_bits()]
                })
                .collect();
            let t = trigger_mut(w, trigger).ok_or(Decline)?;
            t.points = points;
            t.indices = (0..4).map(Some).collect();
        }
        Call::TriggerAddToArea { trigger, position } => {
            let mut t = w.made.triggers.remove(&trigger).ok_or(Decline)?;
            let area = w.runner.server.area.as_mut().ok_or(Decline)?;
            t.object.set_position(position.map(f32::to_bits), false);
            t.object.area = area.header.id;
            area.objects.insert(ObjectId(trigger), Thing::Trigger(Box::new(t)));
            area.add_to_list(ObjectId(trigger));
            area.subareas.push(ObjectId(trigger));
            w.runner.server.ai.add(trigger, 0);
        }
        Call::ArmTrap { target, on, trap } => {
            let area = w.runner.server.area.as_mut().ok_or(Decline)?;
            match (on, area.objects.get_mut(&ObjectId(target))) {
                (TrapOn::Door, Some(Thing::Door(d))) => {
                    d.trap_flag = 1;
                    d.trap_type = trap.trap_type;
                    d.scripts[DOOR_TRAP_SCRIPT] = trap.script;
                    d.trap_detect_dc = trap.detect_dc;
                    d.disarm_dc = trap.disarm_dc;
                    d.trap_detectable = 1;
                    d.trap_disarmable = 0;
                    d.trap_one_shot = 1;
                    d.owner_demolitions = trap.owner as u32;
                }
                (TrapOn::Placeable, Some(Thing::Placeable(p))) => {
                    p.trap_flag = 1;
                    p.trap_type = trap.trap_type;
                    p.scripts[PLACEABLE_TRAP_SCRIPT] = trap.script;
                    p.trap_detect_dc = trap.detect_dc;
                    p.disarm_dc = trap.disarm_dc;
                    p.trap_detectable = 1;
                    p.trap_disarmable = 0;
                    p.trap_one_shot = 1;
                    p.owner_demolitions = trap.owner as u32;
                }
                _ => return Err(Decline),
            }
        }
        Call::SetTrapTrigger { target, trigger, .. } => w.runner.server.state_mut(target).trap_trigger = trigger,
        Call::SetFadeOutTime { id, value } => {
            crate::client_update::set_fade(w.runner, id, tsl_objects::object::Fade::Out, value);
            if let Some(Thing::Trigger(t)) = w.runner.thing(id) {
                let deleted = crate::presentation::TrapTriggerDeleted {
                    trigger: id,
                    mode: value,
                    trap_type: t.trap_type,
                    position: t.object.position(),
                };
                crate::presentation::trap_trigger_deleted(w.runner, deleted);
            }
        }
        Call::BreakConcealment { id } => w.runner.set_stealth_mode(id, false, 0),
        Call::PlaySoundSet { id, sound, .. } => crate::use_client::voice_chat(w.runner, id, sound as u8),
        // The client's side and what the simulation holds no model of (the module's notes).
        Call::ExamineMineMessage { .. } | Call::ClearActivities { .. } => {}
        _ => return Err(Decline),
    }
    Ok(())
}
