//! tsl-combat's `heads::HeadCalls` over the rules view: the attack action's and the combat
//! action's questions about the area (`HeadFacts`, supplied by the simulation: the rooms' line of
//! sight and direct line, the walkers' radii and heights) and what they hand on recorded in
//! `CombatRecord::heads` (`HeadRecord`: the nodes queued at the front in the game's order, the
//! pathfinding record's writes, the client party bar's messages).
//!
//! Not modelled here, so Left (the simulation keeps its old approximation for those attacks):
//! GetUseRange (door and placeable targets), a direct line that isn't clear (the game's hit
//! report point isn't worked out by tsl-walkmesh's TestDirectLine), a target in no area. The
//! combat action's equips, item casts, re-target and weapon switch cases run through
//! `item_cast_view.rs` (tsl-combat's `item_cast` lifts; RunEquip and RunUnequip recorded).

use std::collections::HashMap;

use tsl_combat::heads::{ActionParam, HeadCalls, ItemCastFacts, MoveToFront};
use tsl_combat::item_cast::{self, ItemCastArgs};
use tsl_combat::{Answer, Left};

use crate::item_cast_view::ItemCastOp;

use crate::object::ObjectId;
use crate::rules_view::RulesView;

/// A line between two points: Some(clear) or None where it can't be told.
pub type Line<'a> = Box<dyn Fn([f32; 3], [f32; 3]) -> Option<bool> + 'a>;
/// A walk from a point to another with a radius and height, and the object the walker's record
/// passes over when the head has set it (the lightsaber throw's target; None: the
/// walker's own): TestDirectLine's code (1 clear) or None where it can't be told.
pub type Walk<'a> = Box<dyn Fn([f32; 3], [f32; 3], f32, f32, Option<u32>) -> Option<i32> + 'a>;

/// A door target's GetUseRange as the simulation works it out: the door, the walker's radius
/// (+4), its request's goal and goal range, and GetUseRange's two flags give the
/// range and the use point (with the walkmesh height); None where it can't be told.
pub type DoorRange<'a> = Box<dyn Fn(u32, f32, u32, f32, bool, bool) -> Option<(f32, [f32; 3])> + 'a>;
/// for a door: its use point nearest the walker (the walkmesh's height not added).
pub type DoorPoint<'a> = Box<dyn Fn(u32) -> Option<[f32; 3]> + 'a>;

/// A placeable target's GetUseRange as the simulation works it out: the placeable and `flag5`
/// give the range and nearest action point; None where it can't be told.
pub type PlaceableRange<'a> = Box<dyn Fn(u32, bool) -> Option<(f32, [f32; 3])> + 'a>;

/// What the simulation supplies for the heads.
pub struct HeadFacts<'a> {
    pub line_of_sight: Line<'a>,
    pub direct_line: Walk<'a>,
    /// The creatures' CPathfindInformation radius (+4) and height.
    pub walkers: HashMap<u32, (f32, f32)>,
    /// A door target's use range and use point (None: the head's door cases are Left).
    pub door_range: Option<DoorRange<'a>>,
    pub door_point: Option<DoorPoint<'a>>,
    /// A placeable target's use range and nearest action point.
    pub placeable_range: Option<PlaceableRange<'a>>,
    pub placeable_point: Option<DoorPoint<'a>>,
    /// Each walker's CPathfindInformation goal and goal range as its request held
    /// them when the view was made (the engine reads them from the creature's own record, where the
    /// last head, or the walk, left them); a head's writes in the view take over from there.
    pub requests: HashMap<u32, (u32, f32)>,
}

/// A node the heads queued at the front of a creature's queue.
#[derive(Clone, Debug, PartialEq)]
pub enum HeadNode {
    /// AddActionToFront(kind, group, parameters).
    Action { kind: u32, group: u16, params: Vec<ActionParam> },
    /// AddMoveToPointActionToFront.
    Move(MoveToFront),
}

/// What the heads handed on, in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeadRecord {
    pub nodes: Vec<(ObjectId, HeadNode)>,
    /// The pathfinding record's goal and goal range writes: (creature, goal
    /// range), the field not written None.
    pub pathing: Vec<(ObjectId, Option<u32>, Option<f32>)>,
    /// The pathfinding record's writes (the object its creature test passes over): the
    /// lightsaber throw's target, which the engine never puts back.
    pub ignored: Vec<(ObjectId, u32)>,
    /// The client party bar's messages (creature, strref).
    pub party_messages: Vec<(ObjectId, u32)>,
}

impl RulesView<'_> {
    fn head_facts(&self) -> Answer<&HeadFacts<'_>> {
        self.heads.as_ref().ok_or(Left)
    }
}

impl HeadCalls for RulesView<'_> {
    fn party_combat_message(&mut self, c: ObjectId, strref: u32) -> Answer<()> {
        self.combat.heads.party_messages.push((c, strref));
        Ok(())
    }
    fn set_pathing_goal_range(&mut self, c: ObjectId, range: f32) -> Answer<()> {
        self.combat.heads.pathing.push((c, None, Some(range)));
        Ok(())
    }
    fn set_pathing_goal(&mut self, c: ObjectId, goal: u32) -> Answer<()> {
        self.combat.heads.pathing.push((c, Some(goal), None));
        Ok(())
    }
    /// Recorded, and seen by this view's later direct lines of the creature (the simulation's
    /// walker keeps it no more than the goal and goal range).
    fn set_pathing_ignored(&mut self, c: ObjectId, object: u32) -> Answer<()> {
        self.combat.heads.ignored.push((c, object));
        Ok(())
    }
    fn pathing_radius_height(&self, c: ObjectId) -> Answer<(f32, f32)> {
        self.head_facts()?.walkers.get(&c.0).copied().ok_or(Left)
    }
    /// CSWSCreature::GetUseRange for a door or placeable (others are Left): the range from the
    /// walker's request - the goal and goal range the head wrote last, else the ones the
    /// walker's record held - and its radius (+4), and the use point the simulation worked out.
    fn use_range(&mut self, c: ObjectId, target: u32, _position: [f32; 3], flag5: u32, flag6: u32) -> Answer<(f32, [f32; 3])> {
        let facts = self.head_facts()?;
        if let Some(door) = facts.door_range.as_ref() {
            let (radius, _) = facts.walkers.get(&c.0).copied().ok_or(Left)?;
            let (stored_goal, stored_range) = facts.requests.get(&c.0).copied().unwrap_or((crate::INVALID.0, 0.0));
            let pathing = &self.combat.heads.pathing;
            let goal = pathing.iter().rev().find(|(o, g, _)| *o == c && g.is_some()).and_then(|(_, g, _)| *g).unwrap_or(stored_goal);
            let goal_range = pathing.iter().rev().find(|(o, _, r)| *o == c && r.is_some()).and_then(|(_, _, r)| *r).unwrap_or(stored_range);
            if let Some(found) = door(target, radius, goal, goal_range, flag5 != 0, flag6 != 0) {
                return Ok(found);
            }
        }
        if let Some(placeable) = facts.placeable_range.as_ref()
            && let Some(found) = placeable(target, flag5 != 0)
        {
            return Ok(found);
        }
        Err(Left)
    }
    /// on a door: its use point nearest the walker.
    fn door_use_point(&mut self, door: u32, _from: [f32; 3]) -> Answer<[f32; 3]> {
        let point = self.head_facts()?.door_point.as_ref().ok_or(Left)?;
        point(door).ok_or(Left)
    }
    /// CSWSPlaceable::GetNearestActionPoint: the placeable's nearest action point to the walker.
    fn placeable_action_point(&mut self, placeable: u32, _from: [f32; 3]) -> Answer<[f32; 3]> {
        let point = self.head_facts()?.placeable_point.as_ref().ok_or(Left)?;
        point(placeable).ok_or(Left)
    }
    fn line_of_sight(&self, _c: ObjectId, from: [f32; 3], to: [f32; 3], _target: u32, _ranged: u32) -> Answer<bool> {
        (self.head_facts()?.line_of_sight)(from, to).ok_or(Left)
    }
    /// A clear walk is answered; a blocked one needs the hit report's point, which isn't
    /// worked out here: Left. The creature test passes over the object the head last set at
    /// the record's in this view.
    fn direct_line(&self, c: ObjectId, from: [f32; 3], to: [f32; 3], radius: f32, height: f32) -> Answer<(i32, [f32; 3])> {
        let ignored = self.combat.heads.ignored.iter().rev().find(|(o, _)| *o == c).map(|(_, id)| *id);
        match (self.head_facts()?.direct_line)(from, to, radius, height, ignored) {
            Some(1) => Ok((1, [0.0; 3])),
            _ => Err(Left),
        }
    }
    fn add_action_to_front(&mut self, c: ObjectId, kind: u32, group: u16, params: &[ActionParam]) -> Answer<()> {
        self.combat.heads.nodes.push((c, HeadNode::Action { kind, group, params: params.to_vec() }));
        Ok(())
    }
    fn add_move_to_front(&mut self, c: ObjectId, mv: &MoveToFront) -> Answer<()> {
        self.combat.heads.nodes.push((c, HeadNode::Move(*mv)));
        Ok(())
    }
    fn is_creature_model(&self, c: ObjectId) -> Answer<bool> {
        self.sized_model(c)
    }
    fn tag_is(&self, c: ObjectId, tag: &[u8]) -> Answer<bool> {
        Ok(self.c(c).object.tag.eq_ignore_ascii_case(tag))
    }
    /// The client's party's first character, else the player.
    fn party_leader_id(&self) -> Answer<u32> {
        Ok(self.server.client_party.first().copied().unwrap_or(self.server.player))
    }
    fn stats_ai_state(&self, c: ObjectId) -> Answer<u16> {
        Ok(self.c(c).stats.ai_state)
    }
    /// Recorded for the simulation (tsl-items' RunEquip there).
    fn run_equip(&mut self, c: ObjectId, item: u32, slot: u32, flag: u32) -> Answer<()> {
        self.combat.item_casts.ops.push((c, ItemCastOp::RunEquip { item, slot, flag }));
        Ok(())
    }
    /// Recorded for the simulation (tsl-items' RunUnequip(item, container, 1, 0, flag, 0)).
    fn run_unequip(&mut self, c: ObjectId, item: u32, slot: u32, flag: u32) -> Answer<()> {
        self.combat.item_casts.ops.push((c, ItemCastOp::RunUnequip { item, container: slot, flag }));
        Ok(())
    }
    fn item_cast_facts(&self, c: ObjectId, item: u32, property: u32) -> Answer<Option<ItemCastFacts>> {
        crate::item_cast_view::item_cast_facts(self, c.0, item, property)
    }
    /// tsl-combat's lift with add to front 1 and from the round 1, as case 10 calls it.
    fn add_item_cast_spell_actions(&mut self, c: ObjectId, item: u32, property: u32, p3: u32, point: [u32; 3], target: u32, p84: u32, p48: u32) -> Answer<()> {
        let args = ItemCastArgs { item, property, sub: p3, point, target, arg_84: p84, area_target: p48, front: 1, from_round: 1 };
        item_cast::add_item_cast_spell_actions(self, c.0, &args).map(|_| ())
    }
    fn retarget_action(&mut self, c: ObjectId, flag: u32, target: u32) -> Answer<()> {
        item_cast::retarget(self, c.0, flag, target, 0, 0, 1, 1).map(|_| ())
    }
    fn weapon_switch_action(&mut self, c: ObjectId) -> Answer<()> {
        item_cast::weapon_switch(self, c.0, 1).map(|_| ())
    }
}
