//! tsl-combat's `item_cast::ItemCastWorld` over the rules view:
//! the creatures the view holds (their fields, equipment and inventory, rounds), what the
//! simulation supplies in `CastFacts` (the area's objects, the visible lists, the personal
//! spaces, the queues' action kinds, the party's items, answers, the party
//! table's flags) and the rule tables; what the item casts hand on is recorded in order in
//! `CombatRecord::item_casts` for the simulation to carry out.
//!
//! The heads' calls of AIActionCombat's cases 6, 7, 10, 13 and 14 (`HeadCalls`'s RunEquip
//! RunUnequip, the item cast's facts and AddItemCastSpellActions, and
//! ) are answered here too: the item casts run tsl-combat's lifts over this view
//! RunEquip and RunUnequip are recorded for the simulation (tsl-items' lifts there).
//!
//! Left: UseSkill (a skill property: the caller's); (a trap kit's property) is recorded as an
//! op (`ItemCastOp::SetTrap`) for the simulation to run through tsl-actions' `add_mine_actions`; an item
//! the view and the facts don't hold.

use tsl_combat::heads::{ActionParam, ItemCastFacts, MoveToFront};
use tsl_combat::item_cast::{CreatureFacts, ItemCastWorld, ItemFacts, ObjectFacts, PropertyFacts};
use tsl_combat::{Answer, CreatureField, Fields, Left, RoundActionData, Settings, creature_field};

use crate::item::Item;
use crate::object::ObjectId;
use crate::rules_view::RulesView;

const INVALID: u32 = 0x7f00_0000;

/// What the item casts and the heads' other cases handed on, in the game's order.
#[derive(Clone, Debug, PartialEq)]
pub enum ItemCastOp {
    /// AddAction (`front` false) / AddActionToFront.
    Action { front: bool, kind: u32, group: u16, params: Vec<ActionParam> },
    /// AddMoveToPointAction / AddMoveToPointActionToFront.
    Move { front: bool, mv: MoveToFront },
    /// CSWSObject::ClearAllActions(flag).
    ClearAllActions(u32),
    /// CSWSCreature::ActionManager(n).
    ActionManager(u32),
    /// The client party bar's message.
    PartyMessage(u32),
    /// CSWSCreature::ComputeAIState.
    ComputeAiState,
    CombatState(u32),
    /// The party table's.
    PartyTableTutorial(u32),
    /// A script event (kind, integer 0) to the area from itself, at once.
    AreaEvent { area: u32, kind: u16, integer: i32 },
    /// CSWSCreature::RunEquip(item, slot, flag) (AIActionCombat's case 6).
    RunEquip { item: u32, slot: u32, flag: u32 },
    /// CSWSCreature::RunUnequip(item, container, 1, 0, flag, 0) (case 7).
    RunUnequip { item: u32, container: u32, flag: u32 },
    /// : the mine's set
    /// action queued by tsl-actions' `add_mine_actions`, whose answer is the simulation's (the
    /// view answers 1 for it).
    SetTrap { item: u32, target: u32, location: [u32; 3], area: u32 },
}

/// The ops in order, by creature.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemCastRecord {
    pub ops: Vec<(ObjectId, ItemCastOp)>,
}

/// An item's facts as the item casts read them, from tsl-world's item.
pub fn item_facts(item: &Item, base_type: u8) -> (ItemFacts, Vec<PropertyFacts>) {
    let facts = ItemFacts { base_type, upgrades: item.upgrades };
    let properties = item.properties[0].iter().map(|p| PropertyFacts { kind: p.kind, subtype: p.subtype, cost_value: p.cost_value, useable: p.useable as u8, upgrade_type: p.upgrade_type }).collect();
    (facts, properties)
}

impl RulesView<'_> {
    fn push_op(&mut self, c: u32, op: ItemCastOp) {
        self.combat.item_casts.ops.push((ObjectId(c), op));
    }

    /// An item held by one of the view's creatures (equipped or in its inventory).
    fn held_item(&self, id: u32) -> Option<&Item> {
        self.creatures.iter().find_map(|c| c.equipment.iter().map(|(_, i)| i).chain(c.inventory.iter()).find(|i| i.object.id.0 == id))
    }

    fn item_of(&self, id: u32) -> Answer<Option<(ItemFacts, Vec<PropertyFacts>)>> {
        if let Some(item) = self.held_item(id) {
            let base = self.tables.base_items.get(item.base_item as usize).map_or(0, |b| b.item_type);
            return Ok(Some(item_facts(item, base)));
        }
        let facts = self.casts.as_ref().ok_or(Left)?;
        match facts.items.get(&id) {
            Some(f) => Ok(Some(f.clone())),
            // An item nobody the simulation knows holds: the game's lookup would fail too only
            // if it isn't anywhere; the simulation lists every item it has.
            None if facts.items_complete => Ok(None),
            None => Err(Left),
        }
    }
}

/// An area id as GetArea answers it: none for 0 or OBJECT_INVALID.
fn area_of(id: u32) -> Option<u32> {
    (id != 0 && id != INVALID).then_some(id)
}

impl ItemCastWorld for RulesView<'_> {
    fn creature(&self, c: u32) -> Answer<CreatureFacts> {
        let cr = self.creature(ObjectId(c)).ok_or(Left)?;
        Ok(CreatureFacts {
            id: c,
            commandable: cr.commandable != 0,
            in_combat: self.creature_field(ObjectId(c), creature_field::IN_COMBAT),
            party: cr.party_member != 0,
            position: cr.object.position.map(f32::from_bits),
            area: area_of(cr.object.area.0),
        })
    }
    fn object(&self, id: u32) -> Answer<Option<ObjectFacts>> {
        if let Some(c) = self.creature(ObjectId(id)) {
            return Ok(Some(ObjectFacts { creature: true, area: area_of(c.object.area.0), position: c.object.position.map(f32::from_bits) }));
        }
        let facts = self.casts.as_ref().ok_or(Left)?;
        Ok(facts.objects.get(&id).map(|&(kind, area, position)| ObjectFacts { creature: kind == 5, area: area_of(area), position }))
    }
    fn visible_flags(&self, c: u32, id: u32) -> Answer<Option<u8>> {
        Ok(self.casts.as_ref().ok_or(Left)?.visible.get(&(c, id)).copied())
    }
    fn item(&self, item: u32) -> Answer<Option<ItemFacts>> {
        Ok(self.item_of(item)?.map(|f| f.0))
    }
    fn active_property(&self, item: u32, index: u32) -> Answer<Option<PropertyFacts>> {
        let Some((_, properties)) = self.item_of(item)? else { return Err(Left) };
        Ok(if (index as i32) < 0 { None } else { properties.get(index as usize).copied() })
    }
    /// The equipment's slot 0x100, else 0x80, of base item type 0x30.
    fn launcher_equipped(&self, c: u32) -> Answer<bool> {
        let cr = self.creature(ObjectId(c)).ok_or(Left)?;
        let launcher = |slot: u32| cr.equipment.iter().rev().find(|(s, _)| *s == slot).and_then(|(_, i)| self.tables.base_items.get(i.base_item as usize)).is_some_and(|b| b.item_type == 0x30);
        Ok(launcher(0x100) || launcher(0x80))
    }
    fn spell_range_letter(&self, spell: u32) -> Answer<Option<u8>> {
        Ok(self.tables.spells.get(spell as usize).map(|s| s.range))
    }
    fn spell_ranges(&self) -> Answer<[f32; 6]> {
        Ok(self.tables.spell_ranges)
    }
    fn personal_space(&self, c: u32) -> Answer<f32> {
        self.casts.as_ref().and_then(|f| f.personal_spaces.get(&c).copied()).ok_or(Left)
    }
    fn round_has_due_action(&self, c: u32) -> Answer<bool> {
        let round = &self.creature(ObjectId(c)).ok_or(Left)?.combat_round;
        let timer = round.get(0xa94, 4) as i32;
        Ok(round.actions.front().is_some_and(|a| a.due <= timer))
    }
    fn has_node(&self, c: u32, kind: u32) -> Answer<bool> {
        Ok(self.casts.as_ref().ok_or(Left)?.queues.get(&c).ok_or(Left)?.contains(&kind))
    }
    fn queue_empty(&self, c: u32) -> Answer<bool> {
        Ok(self.casts.as_ref().ok_or(Left)?.queues.get(&c).ok_or(Left)?.is_empty())
    }
    fn can_use_item(&self, c: u32, item: u32) -> Answer<bool> {
        self.casts.as_ref().ok_or(Left)?.usable.get(&(c, item)).copied().ok_or(Left)
    }
    fn party_table_flags(&self) -> Answer<Option<u32>> {
        Ok(self.casts.as_ref().ok_or(Left)?.party_table_flags)
    }
    fn round_duration_base(&self) -> Answer<i32> {
        Ok(Settings::round_duration_base(self))
    }
    fn set_field(&mut self, c: u32, offset: u16, value: u32) -> Answer<()> {
        self.owned(ObjectId(c)).ok_or(Left)?;
        self.set_creature_field(ObjectId(c), CreatureField(offset, 4), value);
        Ok(())
    }
    fn add_round_action(&mut self, c: u32, action: RoundActionData, second_target: Option<u32>) -> Answer<()> {
        let id = ObjectId(c);
        self.owned(id).ok_or(Left)?;
        if let Some(target) = second_target
            && self.creature_field(id, creature_field::SECOND_TARGET) == INVALID
        {
            self.set_creature_field(id, creature_field::SECOND_TARGET, target);
        }
        self.owned(id).ok_or(Left)?.combat_round.add_action(action);
        Ok(())
    }
    fn action_manager(&mut self, c: u32, n: u32) -> Answer<()> {
        self.push_op(c, ItemCastOp::ActionManager(n));
        if n == 4 && self.creature_field(ObjectId(c), creature_field::IN_COMBAT) == 0 && c == self.server.player {
            if let Some(casts) = self.casts.as_mut()
                && let Some(q) = casts.queues.get_mut(&c)
            {
                q.clear();
            }
        }
        Ok(())
    }
    fn add_action(&mut self, c: u32, front: bool, kind: u32, group: u16, params: &[ActionParam]) -> Answer<()> {
        self.push_op(c, ItemCastOp::Action { front, kind, group, params: params.to_vec() });
        if let Some(casts) = self.casts.as_mut()
            && let Some(q) = casts.queues.get_mut(&c)
        {
            if front {
                q.insert(0, kind);
            } else {
                q.push(kind);
            }
        }
        Ok(())
    }
    fn add_move(&mut self, c: u32, front: bool, mv: &MoveToFront) -> Answer<()> {
        self.push_op(c, ItemCastOp::Move { front, mv: *mv });
        if let Some(casts) = self.casts.as_mut()
            && let Some(q) = casts.queues.get_mut(&c)
        {
            // Action kind 1 = MoveToPoint.
            if front {
                q.insert(0, 1);
            } else {
                q.push(1);
            }
        }
        Ok(())
    }
    fn party_combat_message(&mut self, c: u32, strref: u32) -> Answer<()> {
        self.push_op(c, ItemCastOp::PartyMessage(strref));
        Ok(())
    }
    fn clear_all_actions(&mut self, c: u32, flag: u32) -> Answer<()> {
        self.push_op(c, ItemCastOp::ClearAllActions(flag));
        if let Some(casts) = self.casts.as_mut()
            && let Some(q) = casts.queues.get_mut(&c)
        {
            q.clear();
        }
        Ok(())
    }
    fn compute_ai_state(&mut self, c: u32) -> Answer<()> {
        self.push_op(c, ItemCastOp::ComputeAiState);
        Ok(())
    }
    fn combat_state(&mut self, c: u32, id: u32) -> Answer<()> {
        self.push_op(c, ItemCastOp::CombatState(id));
        Ok(())
    }
    fn set_trap(&mut self, c: u32, item: u32, target: u32, location: [u32; 3], area: u32) -> Answer<u32> {
        self.push_op(c, ItemCastOp::SetTrap { item, target, location, area });
        Ok(1)
    }
    fn set_party_table_tutorial(&mut self, value: u32) -> Answer<()> {
        let player = self.server.player;
        self.push_op(player, ItemCastOp::PartyTableTutorial(value));
        Ok(())
    }
    fn signal_area_event(&mut self, area: u32, kind: u16, integer: i32) -> Answer<()> {
        self.push_op(area, ItemCastOp::AreaEvent { area, kind, integer });
        Ok(())
    }
}

/// The heads' item cast facts: the item's active
/// property's subtype (the spells.2da row), spells.2da's FORCEHOSTILE for it (0 when the cell
/// isn't found), of the row, the remapped spell's HostileSetting (None for no
/// spell) and the item's base item type.
pub fn item_cast_facts(view: &RulesView<'_>, c: u32, item: u32, property: u32) -> Answer<Option<ItemCastFacts>> {
    let Some((facts, properties)) = view.item_of(item)? else { return Ok(None) };
    let Some(p) = (if (property as i32) < 0 { None } else { properties.get(property as usize) }) else { return Ok(None) };
    let row = p.subtype as u32;
    let force_hostile = view.tables.spells.get(row as usize).map_or(0, |s| s.force_hostile);
    let remapped = tsl_combat::item_cast::launcher_spell(row, ItemCastWorld::launcher_equipped(view, c)?);
    let spell_154 = view.tables.spells.get(remapped as usize).map(|s| s.hostile as u32);
    Ok(Some(ItemCastFacts { row, force_hostile, remapped, spell_154, base_item_ac: facts.base_type }))
}
