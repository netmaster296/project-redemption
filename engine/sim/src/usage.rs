//! **Using a placeable** is tsl-actions' `use_object`, run over the simulation by interact.rs
//!
//! **Equipping** adds action 8 (the item, the slot's bit 1 << slot and the instant flag) at the
//! tail, replacing one queued for the same slot or item; unequipping adds action 0xb (the item
//! no container, the instant flag), replacing one for the item: tsl-actions' AddEquipItemActions
//! and AddUnequipActions (equip_actions.rs) over the simulation (object_ai.rs). The handlers are
//! tsl-actions' too (AIActionEquipItem, AIActionUnequipItem): they fail for a dead creature (a
//! party member below 1 hit point too); otherwise RunEquip and RunUnequip are
//! tsl-items' lifts over `SimItems`: the
//! item comes out of the repository that holds it (a party member's is the party's) into the
//! slot, a stack gives one item, the slot's occupant goes back first, the main hand's weapon
//! taken off lets the off hand's move across, the module's equip event (0x26) and the
//! acquisition events of the possessor changes go on the queue, and armour switches the
//! appearance its appearance.2da column names. An unequip action of a creature without a player
//! fails although the item came off (RunUnequip answers 0 then, as in the game).
//!
//! CanEquipItem is tsl-items' lift (`equip_rules.rs`: proficiency, the use limitations, the
//! two-handed rule and the second weapon set), and the weapon set swap (action 0x47) is
//! `ai_switch_weapons` below.

use tsl_nwscript::commands::actions::Outcome;
use tsl_nwscript::commands::{INVALID, kind as object_kind};
use tsl_nwscript::vm::Value;

use crate::actions::Called;
use crate::script::{Observer, Runner};

/// How many inventory slots a script can name (INVENTORY_SLOT_HEAD .. INVENTORY_SLOT_LEFTWEAPON2).
const SLOTS: i32 = 0x14;

impl Runner {
    /// ActionEquipItem(item, slot, instant) and ActionUnequipItem(item, instant): the node they
    /// add to the caller's queue. Called by `action_call`.
    pub(crate) fn item_action_call(&mut self, me: u32, name: &str, a: &[Value]) -> Called {
        const ARGS: Called = Called::NotModelled("arguments of unexpected types");
        let object = |i: usize| match a.get(i) {
            Some(Value::Object(o)) => Some(*o),
            _ => None,
        };
        let int = |i: usize| match a.get(i) {
            Some(Value::Int(v)) => Some(*v),
            _ => None,
        };
        let creature = self.creature_of(me).is_some();
        match name {
            // : the slot is 0..0x13 (its bit is what the action carries); the
            // item must be an item, the caller a creature.
            "ActionEquipItem" => {
                let (Some(item), Some(slot)) = (object(0), int(1)) else { return ARGS };
                let instant = if a.len() > 2 { int(2).unwrap_or(0) } else { 0 };
                if !(0..SLOTS).contains(&slot) || !creature || self.object_kind(item) != Some(object_kind::ITEM) {
                    return Called::Done;
                }
                self.add_equip_actions(me, item, 1u32 << slot, instant);
                Called::Done
            }
            "ActionUnequipItem" => {
                let Some(item) = object(0) else { return ARGS };
                let instant = if a.len() > 1 { int(1).unwrap_or(0) } else { 0 };
                if !creature || self.object_kind(item) != Some(object_kind::ITEM) {
                    return Called::Done;
                }
                self.add_unequip_actions(me, item, instant);
                Called::Done
            }
            _ => Called::NotModelled("not an item action"),
        }
    }

    /// ActionEquipItem's CSWSCreature::AddEquipItemActions(item, 1 << slot, 0, 0, instant, 0, 0, 0)
    /// : tsl-actions' lift (equip_actions.rs) over the simulation.
    fn add_equip_actions(&mut self, me: u32, item: u32, mask: u32, instant: i32) {
        self.with_adders(me, |w| tsl_actions::equip_actions::add_equip_item_actions(w, me, item, mask, 0, 0, instant as u32, 0, 0, 0));
    }

    /// Equips the highest expected-damage melee or ranged weapon from the creature's inventory
    /// (or party inventory for party members) for `ActionEquipMostDamagingMelee/Ranged`.
    pub(crate) fn equip_most_damaging(&mut self, me: u32, ranged: bool, off_hand: bool) {
        if self.creature_of(me).is_none() || !self.commandable(me) {
            return;
        }
        let slot: i32 = if off_hand { 5 } else { 4 }; // INVENTORY_SLOT_LEFTWEAPON (5) / RIGHTWEAPON (4)
        let slot_mask = 1u32 << slot;
        let is_party = self.party_member(me);
        let candidates: Vec<(u32, u32)> = {
            let items: &[tsl_world::Item] = if is_party {
                &self.server.party.items
            } else {
                match self.creature_of(me) {
                    Some(c) => &c.data.inventory,
                    None => return,
                }
            };
            items.iter().map(|i| (i.object.id.0, i.base_item)).collect()
        };
        let mut best: Option<(f32, u32)> = None;
        for (item_id, base_item) in candidates {
            let Some(tables) = self.server.rules.rule_tables.as_ref() else { break };
            let Some(def) = tables.base_items.get(base_item as usize) else { continue };
            if ((def.equipable_slots as u32) & slot_mask) == 0 {
                continue;
            }
            let is_ranged = def.ranged != 0;
            if is_ranged != ranged {
                continue;
            }
            if def.num_dice == 0 || def.die == 0 {
                continue;
            }
            let avg = f32::from(def.num_dice) * (f32::from(def.die) + 1.0) * 0.5;
            if best.is_none_or(|(b, _)| avg > b) {
                best = Some((avg, item_id));
            }
        }
        if let Some((_, item_id)) = best {
            self.add_equip_actions(me, item_id, slot_mask, 0);
        }
    }

    fn add_unequip_actions(&mut self, me: u32, item: u32, instant: i32) {
        self.with_adders(me, |w| tsl_actions::equip_actions::add_unequip_actions(w, me, item, INVALID, 0, 0, instant as u32, 0, 0));
    }

    /// RunEquip through tsl-items' lift over the simulation (`SimItems`: CanEquipItem
    /// as the base item's EquipableSlots and the slot's occupant; see items.rs for the rest). True
    /// for an answer of 1; false for a refusal and for what the standalone flow leaves to the game.
    pub(crate) fn run_equip(&mut self, id: u32, item: u32, mask: u32, instant: bool) -> bool {
        let mut world = crate::items::SimItems::new(self);
        world.pin_creature(id);
        world.pin_possessor(item);
        matches!(tsl_items::equip::run_equip(&mut world, id, item, mask, instant as u32), Ok(1))
    }

    /// RunUnequip through tsl-items' lift: true for an answer of 1.
    pub fn run_unequip(&mut self, id: u32, item: u32, container: u32, search: u32, instant: u32, last: u32) -> bool {
        let mut world = crate::items::SimItems::new(self);
        world.pin_creature(id);
        matches!(tsl_items::equip::run_unequip(&mut world, id, item, container, search, None, instant, last), Ok(1))
    }
}

impl Runner {
    /// (action 0x47, ActionSwitchWeapons; the weapon set swap): the four weapon
    /// slots' items come off (the second set's left, the second set's right, the left hand, the
    /// right hand: RunUnequip with `last` set once the second set holds anything), then cross
    /// back on: the second set's right into the right hand, its left into the left, the hands'
    /// into the second set's. Always complete (2), also for a creature without hands to swap.
    /// Not modelled: the ClearAllActions(1) and the combat round's RemoveAllActions it starts
    /// with (the equipment screen clears the queue before queuing the swap), the attack action
    /// it queues again in combat, and (a client check on the creature's
    /// taken as false: `last` is then the second set's being used).
    pub fn ai_switch_weapons(&mut self, id: u32) -> Outcome {
        let Some(c) = self.creature_of(id) else { return Outcome::Complete };
        let held = |mask: u32| c.data.equipment.iter().find(|(m, _)| *m == mask).map(|(_, i)| i.object.id.0);
        let (right, left, right2, left2) = (held(0x10), held(0x20), held(0x4_0000), held(0x8_0000));
        let last = u32::from(right2.is_some() || left2.is_some());
        for item in [left2, right2, left, right].into_iter().flatten() {
            self.run_unequip(id, item, INVALID, 0, 0, last);
        }
        for (item, mask) in [(right2, 0x10), (left2, 0x20), (right, 0x4_0000), (left, 0x8_0000)] {
            if let Some(item) = item {
                self.run_equip(id, item, mask, false);
            }
        }
        Outcome::Complete
    }
}

impl Runner {
    /// Not modelled: the item-use delay ( = 3000 ms in combat, which makes the screen
    /// refuse another use with message 0xa5a9) and the client's tutorial hint (party table flag
    /// 2). The creature's (GetSpellTarget) is set to its id, as does. The
    /// simulation's events run on the next
    /// `frame`s: the caster's travel time is whatever the creature's field holds (0 unless a
    /// cast set it).
    pub fn use_item_from_inventory(&mut self, creature: u32, item: u32, observer: &mut dyn Observer) -> bool {
        use tsl_combat::cast::field;
        if self.creature_of(creature).is_none() {
            return false;
        }
        let Some(properties) = crate::host::find_item(&self.server, item).map(|i| i.properties[0].clone()) else { return false };
        let Some(at) = properties.iter().position(|p| p.kind == 10) else { return false };
        crate::cast::set(self, creature, field::IMPACT_SENT, 0);
        crate::cast::set(self, creature, tsl_combat::creature_field::FIELD_56C, creature);
        let spell = properties[at].subtype as u32;
        let done = crate::combat::with_view_for(self, observer, Some(creature), |v| tsl_combat::cast::impact(v, tsl_world::ObjectId(creature), spell, [0.0; 3], creature, 0, item, 0));
        if !matches!(done, Some(Ok(()))) {
            return false;
        }
        crate::interact::charge_item(self, item, at as u32, creature);
        if crate::combat::in_combat(self, creature) {
            crate::combat::set_field(self, creature, tsl_combat::CreatureField(0x11d8, 4), 3000);
        }
        true
    }
}
