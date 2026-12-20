//! **Equipping** (AddEquipItemActions(item, slot, front, round, flag, extra, no_replace, any)): a
//! creature with an inventory refuses an item already in one of its slots for the body (2), head
//! (1) and hands (0x10, 0x20) unless `any`; one that takes no commands cancels on its player's
//! client (EquipCancel) and refuses; in combat with set the body armour (slot 2) is
//! cancelled with feedback 0xc1. Unless `no_replace`, ReplaceEquipItemActions looks first (when
//! `round` is 0) through the combat round's list for an equip (type 6) of the slot or the item
//! which takes the item and slot, then through the queue for an equip (8) of the slot (word 1) or
//! item (word 0), which takes the item, slot and `flag`. With nothing replaced: in combat with
//! and `round` 0 the round's AddEquipAction(item, slot, flag, extra), else action 8 (the
//! item, the slot, `flag`) at the head (`front`) or tail in a new group. Answers 1 once past the
//! refusals.
//!
//! **Unequipping** (AddUnequipActions(item, container, front, round, flag, w3, w4)): nothing (0
//! and no cancel) for a creature that takes no commands; in combat with the body armour
//! can't come off (UnequipCancel, feedback 0xc2). ReplaceUnequipItemActions(item, container
//! round, flag) looks through the round's list (when `round` is 0) for an unequip (7) of the item
//! then the queue for an unequip (0xb) whose word 0 is the item - which then gets the item in word
//! 0 and **the flag in word 1**, where the container is (the code's own slip). With nothing
//! replaced: the round's AddUnequipAction(item, container, flag) in combat with and
//! `round` 0, else action 0xb (the item, the container, `flag`, w3, w4).
//!
//! **The handlers.** AIActionEquipItem stands the creature first, fails a node
//! with fewer than three words (nothing else), and otherwise reads the item, slot and flag; a dead
//! creature (GetDead), or a party member below 1 hit point, or RunEquip(item, slot, flag) not
//! answering 1 cancels the equip on its player's client (EquipCancel(player, item, slot), when it
//! has a client object and the server its message object) and fails; RunEquip's 1 is done.
//! AIActionUnequipItem reads five words (the item, the container, the flag, w3, w4: words past
//! the count are the constructor's zeros) after the stand, and calls RunUnequip(item, container
//! w4, 0, flag, w3); a failure cancels with UnequipCancel(player, item).

use crate::adders::{AdderWorld, RoundAction, field};
use crate::interact::{Call, Checked, GROUP_NEW, Node, Outcome, Param, dying, kind};

/// The round list's action types.
pub const ROUND_EQUIP: u8 = 6;
pub const ROUND_UNEQUIP: u8 = 7;
/// The slots AddEquipItemActions refuses an equipped item for (body, head, right and left hand).
pub const GUARDED_SLOTS: [u32; 4] = [2, 1, 0x10, 0x20];
/// The body armour's slot.
pub const SLOT_BODY: u32 = 2;
/// The feedback for armour in combat: equipping (0xc1) and taking it off (0xc2).
pub const FEEDBACK_ARMOUR_ON: u32 = 0xc1;
pub const FEEDBACK_ARMOUR_OFF: u32 = 0xc2;

/// What the equip actions read beyond `AdderWorld`.
pub trait EquipWorld: AdderWorld {
    /// CSWSCreature::RunEquip(item, slot, flag) on `id`: its answer.
    fn run_equip(&mut self, id: u32, item: u32, slot: u32, flag: u32) -> Checked<u32>;
    /// CSWSCreature::RunUnequip(item, container, search, 0, flag, last): its answer.
    fn run_unequip(&mut self, id: u32, item: u32, container: u32, search: u32, flag: u32, last: u32) -> Checked<u32>;
}

/// The player to cancel on: the client object's player when there is a client object and a
/// message object.
fn cancel_player<W: AdderWorld + ?Sized>(world: &mut W, id: u32) -> Checked<Option<u32>> {
    let player = world.client_player(id)?;
    let message = world.message()?;
    Ok(player.filter(|_| message))
}

fn in_combat_11e8<W: AdderWorld + ?Sized>(world: &mut W, id: u32) -> Checked<bool> {
    Ok(world.creature_field(id, field::IN_COMBAT)? == 1 && world.creature_field(id, field::BYTE_11E8)? == 1)
}

/// CSWSCreature::ReplaceEquipItemActions(item, slot, round, flag): whether an equip
/// already queued took the item and slot.
pub fn replace_equip_item_actions<W: AdderWorld + ?Sized>(world: &mut W, id: u32, item: u32, slot: u32, round: u32, flag: u32) -> Checked<bool> {
    if round == 0
        && let Some(actions) = world.round_actions(id)?
        && let Some(i) = actions.iter().position(|a: &RoundAction| a.kind == ROUND_EQUIP && (a.slot == slot || a.item == item))
    {
        world.call(Call::RoundActionWord { id, index: i, offset: 0x14, value: item })?;
        world.call(Call::RoundActionWord { id, index: i, offset: 0x1c, value: slot })?;
        return Ok(true);
    }
    let queue = world.queue(id)?;
    let Some(i) = queue.iter().position(|n| n.kind == kind::EQUIP_ITEM && (n.words[1] == slot || n.words[0] == item)) else { return Ok(false) };
    world.call(Call::QueueWord { object: id, index: i, word: 0, value: item })?;
    world.call(Call::QueueWord { object: id, index: i, word: 1, value: slot })?;
    world.call(Call::QueueWord { object: id, index: i, word: 2, value: flag })?;
    Ok(true)
}

/// CSWSCreature::AddEquipItemActions(item, slot, front, round, flag, extra, no_replace, any)
#[allow(clippy::too_many_arguments)]
pub fn add_equip_item_actions<W: AdderWorld + ?Sized>(world: &mut W, id: u32, item: u32, slot: u32, front: u32, round: u32, flag: u32, extra: u32, no_replace: u32, any: u32) -> Checked<u32> {
    if world.has_inventory(id)? && any == 0 && GUARDED_SLOTS.contains(&slot) && world.item_in_inventory(id, item)? {
        return Ok(0);
    }
    let player = cancel_player(world, id)?;
    if world.creature_field(id, field::COMMANDABLE)? == 0 {
        if let Some(player) = player {
            world.call(Call::EquipCancel { player, item, slot })?;
        }
        return Ok(0);
    }
    if in_combat_11e8(world, id)? && slot == SLOT_BODY {
        if let Some(player) = player {
            world.call(Call::EquipCancel { player, item, slot: SLOT_BODY })?;
        }
        world.call(Call::Feedback { id, message: FEEDBACK_ARMOUR_ON, object: None })?;
        return Ok(0);
    }
    if no_replace != 0 || !replace_equip_item_actions(world, id, item, slot, round, flag)? {
        if in_combat_11e8(world, id)? && round == 0 {
            world.call(Call::RoundEquip { id, item, slot, flag, extra })?;
        } else {
            let params = vec![Param::Object(item), Param::Int(slot as i32), Param::Int(flag as i32)];
            if front != 0 {
                world.call(Call::AddActionToFront { object: id, kind: kind::EQUIP_ITEM, group: GROUP_NEW, params })?;
            } else {
                world.call(Call::AddAction { object: id, kind: kind::EQUIP_ITEM, group: GROUP_NEW, params })?;
            }
        }
    }
    Ok(1)
}

/// CSWSCreature::ReplaceUnequipItemActions(item, container, round, flag).
pub fn replace_unequip_item_actions<W: AdderWorld + ?Sized>(world: &mut W, id: u32, item: u32, round: u32, flag: u32) -> Checked<bool> {
    if round == 0
        && let Some(actions) = world.round_actions(id)?
        && let Some(i) = actions.iter().position(|a: &RoundAction| a.kind == ROUND_UNEQUIP && a.item == item)
    {
        world.call(Call::RoundActionWord { id, index: i, offset: 0x14, value: item })?;
        return Ok(true);
    }
    let queue = world.queue(id)?;
    let Some(i) = queue.iter().position(|n| n.kind == kind::UNEQUIP_ITEM && n.words[0] == item) else { return Ok(false) };
    world.call(Call::QueueWord { object: id, index: i, word: 0, value: item })?;
    world.call(Call::QueueWord { object: id, index: i, word: 1, value: flag })?;
    Ok(true)
}

/// CSWSCreature::AddUnequipActions(item, container, front, round, flag, w3, w4).
#[allow(clippy::too_many_arguments)]
pub fn add_unequip_actions<W: AdderWorld + ?Sized>(world: &mut W, id: u32, item: u32, container: u32, front: u32, round: u32, flag: u32, w3: u32, w4: u32) -> Checked<u32> {
    let player = cancel_player(world, id)?;
    if world.creature_field(id, field::COMMANDABLE)? == 0 {
        return Ok(0);
    }
    if in_combat_11e8(world, id)? && world.item_in_slot(id, SLOT_BODY)? == Some(item) {
        if let Some(player) = player {
            world.call(Call::UnequipCancel { player, item })?;
        }
        world.call(Call::Feedback { id, message: FEEDBACK_ARMOUR_OFF, object: None })?;
        return Ok(0);
    }
    if !replace_unequip_item_actions(world, id, item, round, flag)? {
        if in_combat_11e8(world, id)? && round == 0 {
            world.call(Call::RoundUnequip { id, item, container, flag })?;
        } else {
            let params = vec![Param::Object(item), Param::Object(container), Param::Int(flag as i32), Param::Int(w3 as i32), Param::Int(w4 as i32)];
            if front != 0 {
                world.call(Call::AddActionToFront { object: id, kind: kind::UNEQUIP_ITEM, group: GROUP_NEW, params })?;
            } else {
                world.call(Call::AddAction { object: id, kind: kind::UNEQUIP_ITEM, group: GROUP_NEW, params })?;
            }
        }
    }
    Ok(1)
}

/// GetDead, then a party member below 1 hit point.
fn down<W: EquipWorld + ?Sized>(world: &mut W, me: u32) -> Checked<bool> {
    Ok(world.dead(me)? || dying(world, me)?)
}

/// CSWSCreature::AIActionEquipItem.
pub fn ai_action_equip_item<W: EquipWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    world.call(Call::ResetActivity { id: me, n: 2 })?;
    if node.count() < 3 {
        return crate::interact::refuse(world, 0x5be0bf, "AIActionEquipItem: the node has fewer than three parameters");
    }
    let (item, slot, flag) = (node.word(0), node.word(1), node.word(2));
    let is_down = down(world, me)?;
    if !is_down && world.run_equip(me, item, slot, flag)? == 1 {
        return Ok(Outcome::Complete);
    }
    if let Some(player) = cancel_player(world, me)? {
        world.call(Call::EquipCancel { player, item, slot })?;
    }
    if is_down {
        return crate::interact::refuse(world, 0x5be1de, "AIActionEquipItem: the creature is dead (GetDead) or a party member below 1 hit point (GetCurrentHitPoints(0))");
    }
    crate::interact::refuse(world, 0x5be1de, "AIActionEquipItem: RunEquip answered other than 1")
}

/// CSWSCreature::AIActionUnequipItem.
pub fn ai_action_unequip_item<W: EquipWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    world.call(Call::ResetActivity { id: me, n: 2 })?;
    let (item, container, flag, w3, w4) = (node.word(0), node.word(1), node.word(2), node.word(3), node.word(4));
    let is_down = down(world, me)?;
    if !is_down && world.run_unequip(me, item, container, w4, flag, w3)? == 1 {
        return Ok(Outcome::Complete);
    }
    if let Some(player) = cancel_player(world, me)? {
        world.call(Call::UnequipCancel { player, item })?;
    }
    if is_down {
        return crate::interact::refuse(world, 0x5d0be8, "AIActionUnequipItem: the creature is dead (GetDead) or a party member below 1 hit point (GetCurrentHitPoints(0))");
    }
    crate::interact::refuse(world, 0x5d0be8, "AIActionUnequipItem: RunUnequip answered 0")
}
