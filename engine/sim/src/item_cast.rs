//! The item casts in the simulation: UseItem (tsl-combat's
//! `item_cast::use_item`, reached from ActionUseTalentOnObject / AtLocation when the talent is an
//! item's or finds one: `cast.rs`), the round's item cast action that AIActionCombat's
//! case 10 turns into the item cast node (0x2e: tsl-actions' AIActionItemCastSpell, `interact.rs`)
//! the combat action's other cases (13 re-target, 14 weapon switch, 6 and 7 equip and unequip)
//! and a placeable's cast action.
//!
//! What the standalone flow hand on (`ItemCastRecord`) is carried out here in the game's order. Not
//! modelled: the client party bar's message, ComputeAIState, the party table's tutorial flag and
//! its area event (traced), and the party table's flags themselves (answered 0: the simulation
//! keeps no tutorial state).

use tsl_combat::heads::ActionParam;
use tsl_combat::item_cast::{self, PlaceableCastNode, PlaceableCastWorld};
use tsl_combat::{Answer, Left};
use tsl_nwscript::commands::INVALID;
use tsl_nwscript::commands::actions::{Outcome, kind};
use tsl_world::cast_view::CastFacts;
use tsl_world::item_cast_view::{ItemCastOp, ItemCastRecord, item_facts};

use crate::actions::{Called, Node, Param};
use crate::area::Thing;
use crate::cast::trace;
use crate::script::{Observer, Runner};

struct Quiet;

impl Observer for Quiet {}

/// `cast::facts` with what the item casts ask: the party's items (every item the simulation
/// has is then either held by a creature of the area or here: `items_complete`), the creature's
/// for `item`.
pub fn facts(runner: &Runner, caster: u32, item: Option<u32>) -> CastFacts {
    let mut f = crate::cast::facts(runner, caster);
    if let Some(tables) = runner.server.rules.rule_tables.as_ref() {
        for i in &runner.server.party.items {
            let base = tables.base_items.get(i.base_item as usize).map_or(0, |b| b.item_type);
            f.items.insert(i.object.id.0, item_facts(i, base));
        }
        f.items_complete = true;
    }
    if let Some(item) = item
        && let Some(usable) = crate::equip_rules::can_use_lenient(&runner.server, caster, item)
    {
        f.usable.insert((caster, item), usable);
    }
    f
}

/// CSWSCreature::UseItem(item, property, 0, target, location, the caller's area, 0) as the talent
/// functions call it (`clear`: AtLocation's ClearAllActions(1) first).
pub fn use_item(runner: &mut Runner, me: u32, item: u32, property: u8, target: u32, location: [f32; 3], clear: bool) -> Called {
    if clear {
        runner.clear_all_actions(me, true);
    }
    match use_item_answer(runner, me, item, property, 0, target, location, 0) {
        Ok(_) => Called::Done,
        Err(why) => Called::NotModelled(why),
    }
}

/// CSWSCreature::UseItem(item, property, sub, target, location, the creature's area, flag) and what it
/// answers: the player's use-item message (6/9, `sim/src/inputs.rs`: sub from the message, flag 1) and the talent
/// functions' calls. A trap kit's property (type 0x2e) queues the mine's set action ( -> tsl-actions'
/// `add_mine_actions`, in `apply_record` below): its answer is 1 when the action was queued, which is read off the
/// queue (0 when the creature's queue did not grow by a set action for this item).
#[allow(clippy::too_many_arguments)]
pub fn use_item_answer(runner: &mut Runner, me: u32, item: u32, property: u8, sub: u8, target: u32, location: [f32; 3], flag: u32) -> Result<u32, &'static str> {
    let area = runner.creature_of(me).map_or(INVALID, |c| c.data.object.area.0);
    let f = facts(runner, me, Some(item));
    let queued_before = trap_actions(runner, me, item);
    let result = crate::combat::with_view_facts(runner, &mut Quiet, Some(me), true, Some(f), |v| item_cast::use_item(v, me, item, property, sub, target, location.map(f32::to_bits), area, flag));
    trace(|| format!("{me:#x} UseItem {item:#x} property {property} at {target:#x} {location:?}: {result:?}"));
    match result {
        Some(Ok(answer)) => {
            // The view answered 1 for (its ops ran in `apply_record`): the real answer is whether the
            // set action is queued now.
            if trap_actions(runner, me, item) > queued_before { Ok(1) } else if is_trap_kit(runner, item, property) { Ok(0) } else { Ok(answer) }
        }
        Some(Err(Left)) => Err("an item's use the lift leaves to the game"),
        None => Err("no combat view"),
    }
}

/// How many of the creature's queued nodes are a mine's set action (0x1d) for `item`.
fn trap_actions(runner: &Runner, me: u32, item: u32) -> usize {
    runner.server.state(me).map_or(0, |s| s.actions.nodes.iter().filter(|n| n.kind == tsl_actions::adders::mine_kind::SET as u32 && n.object(0) == item).count())
}

/// The item's active property `property` is a trap kit's (type 0x2e: tsl-combat's `PROPERTY_TRAP`).
fn is_trap_kit(runner: &Runner, item: u32, property: u8) -> bool {
    crate::host::find_item(&runner.server, item).and_then(|i| i.properties[0].get(property as usize)).is_some_and(|p| p.kind == item_cast::PROPERTY_TRAP)
}

fn param(p: &ActionParam) -> Param {
    match *p {
        ActionParam::Int(v) => Param::Int(v as i32),
        ActionParam::Float(v) => Param::Float(v),
        ActionParam::Object(v) => Param::Object(v),
    }
}

/// What the item casts handed on, in order.
pub fn apply_record(runner: &mut Runner, record: ItemCastRecord, observer: &mut dyn Observer) {
    for (c, op) in record.ops {
        let id = c.0;
        trace(|| format!("{id:#x} item cast hands on {op:?}"));
        match op {
            ItemCastOp::Action { front, kind: k, group, params } => {
                if runner.server.state(id).is_none() {
                    continue;
                }
                let params = params.iter().map(param).collect();
                let queue = runner.queue_mut(id);
                if front {
                    queue.add_to_front(k, group, params);
                } else {
                    queue.add(k, group, params);
                }
            }
            ItemCastOp::Move { front, mv } => {
                if runner.server.state(id).is_none() {
                    continue;
                }
                let flags = tsl_nwscript::commands::actions::move_flags(mv.run, mv.client_path, mv.timeout, mv.shorten, mv.formation, mv.bits_7, mv.bit_9, mv.bit_10);
                let params = crate::actions::move_params(mv.point, mv.area, mv.target, flags, mv.range, mv.client_path_id, mv.timeout, mv.offset, mv.timer);
                // AddMoveToPointAction(ToFront): the movement state 2, the walk target cleared.
                let m = &mut runner.server.state_mut(id).motion;
                m.movement_state = 2;
                m.clear_target();
                let queue = runner.queue_mut(id);
                if front {
                    queue.add_to_front(kind::MOVE_TO_POINT, mv.group, params);
                } else {
                    queue.add(kind::MOVE_TO_POINT, mv.group, params);
                }
            }
            ItemCastOp::ClearAllActions(flag) => runner.clear_all_actions(id, flag != 0),
            // ActionManager(4) as AddAttackActions' path models it: the player's creature out of
            // combat clears its actions (its ComputeAIState isn't modelled).
            ItemCastOp::ActionManager(n) => {
                if n == 4 && !crate::combat::in_combat(runner, id) && id == runner.server.party.controlled_creature() {
                    runner.clear_all_actions(id, true);
                }
            }
            ItemCastOp::CombatState(_) => crate::combat::enter_combat(runner, id, observer),
            ItemCastOp::RunEquip { item, slot, flag } => {
                runner.run_equip(id, item, slot, flag != 0);
            }
            ItemCastOp::RunUnequip { item, container, flag } => {
                runner.run_unequip(id, item, container, 1, flag, 0);
            }
            // : ActionManager(2), then the set action at the tail in a
            // new group when the creature can use Demolitions and the area still takes a mine.
            ItemCastOp::SetTrap { item, target, location, area } => set_trap(runner, id, item, target, location.map(f32::from_bits), area),
            ItemCastOp::PartyMessage(_) | ItemCastOp::ComputeAiState | ItemCastOp::PartyTableTutorial(_) | ItemCastOp::AreaEvent { .. } => {}
        }
    }
}

/// mine (tsl-actions' `adders::add_mine_actions` over the simulation's adder world, which answers
/// GetPlayerCanSetMines and the Demolitions test from the objects). Each refusal prints its reason.
fn set_trap(runner: &mut Runner, me: u32, item: u32, target: u32, location: [f32; 3], area: u32) {
    use tsl_actions::adders::{add_mine_actions, mine_kind};
    let queued = runner.with_adders(me, |w| add_mine_actions(w, me, item, mine_kind::SET, target, location));
    let who = crate::action_log::who(runner, me);
    let line = match queued {
        Some(1) => {
            trace(|| format!("{me:#x} mine {item:#x}: the set action queued at target {target:#x} {location:?} (area {area:#x})"));
            return;
        }
        Some(_) => format!("{who} UseItem: a trap kit's set refused: the creature takes no commands, its area takes no more mines, the item or the target is not there, or it can't use Demolitions; no set action queued"),
        None => format!("{who} UseItem: a trap kit's set left: a question the simulation has no answer for (counted as not modelled); no set action queued"),
    };
    crate::action_log::note(runner, line);
}

// --- a placeable's cast (0xf) ----------------------------------------------------------------------

/// The placeable cast's world over the simulation: the placeable's fields kept beside it
/// (`State::handler_fields`), the impact as AI event 8 on the placeable (its EventHandler's).
struct PlaceableCast<'r> {
    runner: &'r mut Runner,
}

impl PlaceableCastWorld for PlaceableCast<'_> {
    /// CSWSObject::GetDead: the current and bonus hit points below 1.
    fn dead(&self, p: u32) -> Answer<bool> {
        match self.runner.thing(p) {
            Some(Thing::Placeable(_)) => Ok(crate::event_handlers::dead(self.runner, p)),
            _ => Err(Left),
        }
    }
    fn spell_info(&self, spell: u32) -> Answer<Option<tsl_combat::cast::SpellInfo>> {
        let tables = self.runner.server.rules.rule_tables.as_ref().ok_or(Left)?;
        Ok(tables.spells.get(spell as usize).map(|s| tsl_combat::cast::SpellInfo {
            range: s.range,
            impact_script: s.impact_script,
            class_levels: s.class_levels,
            conj_time: s.conj_time,
            cast_anim: s.cast_anim,
            cast_time: s.cast_time,
            catch_time: s.catch_time,
            proj: s.proj,
            proj_type: s.proj_type,
            user_type: s.user_type,
            force_points: s.force_cost,
            require_mask: s.require_mask,
            forbid_mask: s.forbid_mask,
        }))
    }
    fn position_and_area(&self, p: u32) -> Answer<([f32; 3], Option<u32>)> {
        let o = self.runner.thing(p).ok_or(Left)?.object();
        let area = o.area.0;
        Ok((o.position(), (area != 0 && area != INVALID).then_some(area)))
    }
    fn object_position(&self, id: u32) -> Answer<Option<[f32; 3]>> {
        Ok(self.runner.thing(id).map(|t| t.object().position()))
    }
    /// Kept with the fields the standalone handlers write (`State::handler_fields`).
    fn set_cast_field(&mut self, p: u32, offset: u16, value: u32) -> Answer<()> {
        self.runner.server.state_mut(p).handler_fields.insert((offset, 4), value);
        Ok(())
    }
    fn cast_visual(&mut self, p: u32, spell: u32, target: u32) -> Answer<()> {
        self.cast_visual_at(p, spell, target, [0.0; 3], 0)
    }
    fn cast_visual_at(&mut self, p: u32, spell: u32, target: u32, point: [f32; 3], travel_ms: u32) -> Answer<()> {
        self.runner.server.vfx.requests.push(crate::vfx::Request::Cast {
            caster: p,
            spell,
            target,
            point,
            travel_ms: (travel_ms != 0).then_some(travel_ms),
        });
        Ok(())
    }
    fn schedule_impact(&mut self, p: u32, ms: u32, impact: tsl_combat::cast::Impact) -> Answer<()> {
        let s = &mut self.runner.server;
        s.events.add_delta(&s.clock, 0, ms, p, p, crate::events::kind::SPELL_IMPACT, crate::events::Data::Impact(Box::new(impact)));
        Ok(())
    }
}

/// at a placeable's queue head.
pub fn placeable_cast_action(runner: &mut Runner, id: u32, node: &Node) -> Outcome {
    let n = PlaceableCastNode { spell: node.word(0), unused: node.word(1), target: node.object(2), point: [node.word(3), node.word(4), node.word(5)], flags: node.word(6) };
    let result = item_cast::placeable_cast_spell(&mut PlaceableCast { runner }, id, &n);
    trace(|| format!("{id:#x} placeable cast {n:?}: {result:?}"));
    match result {
        Ok(2) => Outcome::Complete,
        Ok(_) => Outcome::Failed,
        Err(Left) => {
            *runner.stats.actions_not_modelled.entry(kind::CAST_SPELL).or_default() += 1;
            Outcome::Failed
        }
    }
}
