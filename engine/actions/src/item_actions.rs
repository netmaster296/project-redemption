//! - the activity reset; the player the creature is (the cancel and done
//! messages carry its id)
//! - a dead creature, a party member below 1 hit point or an item that isn't there cancels
//! (PickupCancel to the player), clears the flag and fails
//! - an item somebody holds fails with no message and the flag left
//! - farther than 1.1 m from the item (the squared distance against 1.1f * 1.1f stored as a
//! float): the pick-up goes back to the head behind a facing action and a run to the point 1 m
//! from the item towards the creature (the safe location within 0.5 m of it, else the item's
//! place); done. The run flag is only set from 2 m (squared 4.0) out, and is an uninitialized
//! local below that (declined). The node it queues again is built from the frame: its third
//! word is the flag byte with the three low bytes of the item's id above it (AddActionToFront
//! reads an int from the byte's address), `again_flag`
//! - the first run in reach sets the flag and puts the pick-up back behind the working animation
//! (0x274b: the height it compares is a local that nothing has written, 0.0; 1.5 s) and the
//! facing action; done
//! - the second clears the flag after AcquireItem(item, OBJECT_INVALID, container, flag): on 1
//! the player is told and the action is done; otherwise it cancels and fails.
//!
//! **AIActionGiveItem**, node (two words at least, else 3): the item, the object that gets it
//! the amount to split off (-1: none) and a flag that has the party's inventory screen told. A
//! creature out of use range of the receiver runs to its use point (the action again, a facing
//! action at the point, a check of the move and the move itself, the run flag set when the use
//! point is over 5 m away, squared 25.0); done. In range (or not a creature) the item goes:
//! credits are taken off the giver's gold, a Pazaak card off the party's
//! count; an amount splits the stack; the receiver acquires it (a creature
//! through CSWSCreature::AcquireItem with the feedback flag 1, 0 for credits, and the screen told
//! when the receiver is in the party and the flag is set; a placeable; an item that is a
//! container); done.
//!
//! **AIActionTakeItem**, node (one word at least, else 3): the item, the object it comes from
//! and a flag. An item that is there goes to the running object: a creature through AcquireItem
//! (and the in-game screen told when that worked, the flag is set and the object it came from is
//! a party member), a placeable through its AcquireItem; done. No item: failed.

use tsl_walkmesh::Vec3;

use crate::drop_item::DropWorld;
use crate::interact::{Call, Checked, Decline, Flag, INVALID, MoveToPoint, Node, Outcome, Param, add, dot, dying, kind, normalize, object_kind, scale, sub, to_front};

/// Within this of an item the creature picks it up.
const REACH: f32 = 1.1;
/// Farther than this (squared) the walk runs.
const RUN_SQUARED: f64 = 4.0;
/// ComputeSafeLocation's range for the point short of the item.
pub const SAFE_RANGE: f32 = 0.5;
/// The working animation, its speed and length (a low point: the height is 0.0).
pub const ANIMATION: i32 = 0x274b;
const ANIMATION_SPEED: f32 = 1.0;
const ANIMATION_SECONDS: f32 = 1.5;
/// The use point of a receiver farther than this (squared) is run to.
const GIVE_RUN_SQUARED: f64 = 25.0;
/// The in-game screen's notices: an item given to the party, an
/// item taken for it.
pub const GUI_GIVEN: u8 = 7;
pub const GUI_TAKEN: u8 = 8;
/// baseitems.2da's ItemType of credits and of a Pazaak card.
pub const ITEM_TYPE_CREDITS: u8 = 0x17;
pub const ITEM_TYPE_PAZAAK_CARD: u8 = 0x2a;

/// Who acquires, and with which of the game's three AcquireItem functions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acquire {
    /// CSWSCreature::AcquireItem(&item, from, container, flag).
    Creature { container: u32, flag: u32 },
    /// CSWSPlaceable::AcquireItem(&item, from, flag).
    Placeable { flag: u32 },
    /// CSWSItem::AcquireItem(&item, from, flag).
    Item { flag: u32 },
}

/// What the item actions read and ask beyond the drop's world.
pub trait ItemWorld: DropWorld {
    /// An item's place.
    fn item_position(&mut self, item: u32) -> Checked<Vec3>;
    /// CSWSArea::ComputeSafeLocation(point, range, the creature's pathing record, straight, out)
    /// on the creature's area: the place it found, None when it answers other than 1.
    fn safe_location(&mut self, point: Vec3, range: f32, straight: bool) -> Checked<Option<Vec3>>;
    /// `by`'s AcquireItem of `how` for `item` held by `from`: its answer. (The item pointer the
    /// game passes by address is not read again by any of these handlers.)
    fn acquire(&mut self, by: u32, how: Acquire, item: u32, from: u32) -> Checked<u32>;
    /// baseitems.2da's ItemType of the item's base item, read through CSWItem::GetBaseItem.
    fn base_item_type(&mut self, item: u32) -> Checked<u8>;
    /// The item's base item has its Container column set to 1.
    fn base_item_container(&mut self, item: u32) -> Checked<bool>;
    /// CSWSItem::SplitItem(count) on `item`: the new item made and its possessor
    /// when it made one.
    fn split_item(&mut self, item: u32, count: i32) -> Checked<Option<(u32, u32)>>;
}

/// The pick-up node the action queues again (see the module's notes on its third word).
pub fn again_flag(item: u32, flag: u8) -> i32 {
    (flag as u32 | (item & 0x00ff_ffff) << 8) as i32
}

/// CSWSCreature::AIActionPickUpItem.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn ai_action_pick_up_item<W: ItemWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    world.call(Call::ResetActivity { id: me, n: 2 })?;
    let item = node.object(0);
    let container = node.object(1);
    // `memcpy(&flag, node + 0x44, 1)`: the fourth word, which the nodes
    // ActionPickUpItem and the queue make (three words) leave at the constructor's zero.
    let flag = node.word(3) as u8;
    let player = world.drop_client(me)?;
    let possessor = world.item_possessor(item)?;
    let cancel = |world: &mut W| -> Checked<()> {
        if let Some(p) = player {
            world.call(Call::PickupCancel { id: p, item })?;
        }
        world.call(Call::SetFlag { id: me, flag: Flag::PickingUp, value: 0 })
    };
    let fail = |world: &mut W, address: u32, test: &'static str| -> Checked<Outcome> {
        cancel(world)?;
        crate::interact::refuse(world, address, test)
    };
    if world.dead(me)? || dying(world, me)? || possessor.is_none() {
        return fail(world, 0x5cfa5a, "AIActionPickUpItem: the creature is dead (GetDead) or a party member below 1 hit point (GetCurrentHitPoints(0)), or the item is gone (GetItemByGameObjectID)");
    }
    if possessor != Some(INVALID) {
        return crate::interact::refuse(world, 0x5cfa7f, "AIActionPickUpItem: someone already holds the item");
    }
    let place = world.item_position(item)?;
    let me_object = world.object(me)?.ok_or(Decline)?;
    let d = dot(sub(me_object.position, place), sub(me_object.position, place));
    let reach = (REACH as f64 * REACH as f64) as f32;
    let again = vec![Param::Object(item), Param::Object(container), Param::Int(again_flag(item, flag))];
    if reach < d {
        // `fcomp 4.0; test ah, 1; jne`: the run flag is only set from 2 m out.
        if !(d as f64 >= RUN_SQUARED) {
            return Err(Decline);
        }
        to_front(world, kind::PICK_UP_ITEM, node.group, again)?;
        to_front(world, kind::CHANGE_FACING_OBJECT, node.group, vec![Param::Object(item)])?;
        let goal = add(place, scale(normalize(sub(me_object.position, place)), 1.0));
        let goal = world.safe_location(goal, SAFE_RANGE, true)?.unwrap_or(place);
        let mv = MoveToPoint::run_to(node.group, goal, me_object.area, INVALID, 0.0);
        world.call(Call::AddMoveToFront { object: me, mv })?;
        return Ok(Outcome::Complete);
    }
    if world.flag(me, Flag::PickingUp)? == 0 {
        world.call(Call::SetFlag { id: me, flag: Flag::PickingUp, value: 1 })?;
        to_front(world, kind::PICK_UP_ITEM, node.group, again)?;
        to_front(world, kind::PLAY_ANIMATION, node.group, vec![Param::Int(ANIMATION), Param::Float(ANIMATION_SPEED), Param::Float(ANIMATION_SECONDS), Param::Int(1)])?;
        to_front(world, kind::CHANGE_FACING_OBJECT, node.group, vec![Param::Object(item)])?;
        return Ok(Outcome::Complete);
    }
    if possessor == Some(INVALID) && world.acquire(me, Acquire::Creature { container, flag: flag as u32 }, item, INVALID)? == 1 {
        if let Some(p) = player {
            world.call(Call::PickedUpMessage { id: p, item })?;
        }
        world.call(Call::SetFlag { id: me, flag: Flag::PickingUp, value: 0 })?;
        return Ok(Outcome::Complete);
    }
    fail(world, 0x5cff3e, "AIActionPickUpItem: the item was not acquired (AcquireItem answered 0)")
}

/// CSWSObject::AIActionGiveItem.
pub fn ai_action_give_item<W: ItemWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    if node.count() < 2 {
        return crate::interact::refuse(world, 0x5da511, "AIActionGiveItem: the node has fewer than two parameters");
    }
    let me = world.actor();
    let (item, target_id, amount, notify) = (node.object(0), node.object(1), node.int(2), node.int(3));
    let Some(target) = world.object(target_id)? else { return crate::interact::refuse(world, 0x5da590, "AIActionGiveItem: the receiver is not a game object") };
    let giver = world.object(me)?.ok_or(Decline)?;
    if giver.creature && !world.in_use_range(me, target_id, 0.0)? {
        let (point, range) = world.use_range(me, target_id)?;
        let away = sub(giver.position, point);
        // The sum of squares, z first, each added in extended precision and stored once.
        let (x, y, z) = (away[0] as f64, away[1] as f64, away[2] as f64);
        let squares = (z * z + (y * y + x * x)) as f32;
        let run = GIVE_RUN_SQUARED < squares as f64;
        let again = vec![Param::Object(item), Param::Object(target_id), Param::Int(amount), Param::Int(notify)];
        to_front(world, kind::GIVE_ITEM, node.group, again)?;
        to_front(world, kind::CHANGE_FACING_POINT, node.group, point.iter().map(|&f| Param::Float(f)).collect())?;
        to_front(world, kind::CHECK_MOVE_TO_OBJECT_RADIUS, node.group, vec![Param::Object(target_id), Param::Int(run as i32), Param::Float(range), Param::Float(range), Param::Int(1)])?;
        let mut mv = MoveToPoint::run_to(node.group, point, giver.area, target_id, range);
        mv.run = run as u32;
        world.call(Call::AddMoveToFront { object: me, mv })?;
        return Ok(Outcome::Complete);
    }
    if world.item_possessor(item)?.is_none() {
        return crate::interact::refuse(world, 0x5da810, "AIActionGiveItem: the item is gone (GetItemByGameObjectID)");
    }
    let item_type = world.base_item_type(item)?;
    if giver.creature {
        if item_type == ITEM_TYPE_CREDITS {
            let amount = world.stack_size(item)?;
            world.call(Call::TakeGold { id: me, amount: amount as u32 })?;
        } else if item_type == ITEM_TYPE_PAZAAK_CARD {
            world.call(Call::TakeCard { item })?;
        }
    }
    let flag = if item_type == ITEM_TYPE_CREDITS { 0 } else { 1 };
    let mut item = item;
    let mut from = None;
    if amount != -1
        && let Some((split, possessor)) = world.split_item(item, amount)?
    {
        item = split;
        from = Some(possessor);
    }
    let from = match from {
        Some(f) => f,
        None => world.item_possessor(item)?.ok_or(Decline)?,
    };
    if target.kind == object_kind::CREATURE {
        world.acquire(target_id, Acquire::Creature { container: INVALID, flag }, item, from)?;
        if notify != 0 && world.creature(target_id)?.is_some_and(|c| c.party) {
            world.call(Call::GuiItemName)?;
            world.call(Call::GuiInventory { event: GUI_GIVEN, argument: 0 })?;
        }
    } else if target.kind == object_kind::PLACEABLE {
        world.acquire(target_id, Acquire::Placeable { flag }, item, from)?;
    } else if target.kind == object_kind::ITEM && world.base_item_container(target_id)? {
        world.acquire(target_id, Acquire::Item { flag }, item, from)?;
    }
    Ok(Outcome::Complete)
}

/// CSWSObject::AIActionTakeItem.
pub fn ai_action_take_item<W: ItemWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    if node.count() < 1 {
        return crate::interact::refuse(world, 0x5dab95, "AIActionTakeItem: the node has no parameter");
    }
    let me = world.actor();
    let (item, from, flag) = (node.object(0), node.object(1), node.int(2));
    if !world.object(item)?.is_some_and(|o| o.item) {
        return crate::interact::refuse(world, 0x5dac36, "AIActionTakeItem: the item is not a game object or not an item (AsSWSItem)");
    }
    let taker = world.object(me)?.ok_or(Decline)?;
    if taker.kind == object_kind::CREATURE {
        let answer = world.acquire(me, Acquire::Creature { container: INVALID, flag: flag as u32 }, item, from)?;
        if answer != 0 && flag != 0 && world.creature(from)?.is_some_and(|c| c.party) {
            world.call(Call::GuiInventory { event: GUI_TAKEN, argument: 0 })?;
        }
    } else if taker.kind == object_kind::PLACEABLE {
        world.acquire(me, Acquire::Placeable { flag: 1 }, item, from)?;
    }
    Ok(Outcome::Complete)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_requeued_pick_up_carries_the_frames_bytes() {
        // flag byte, then the item id's low three bytes.
        assert_eq!(again_flag(0x7f00_1234, 0xff) as u32, 0x0012_34ff_u32 << 0);
        assert_eq!(again_flag(0x0000_0abc, 1) as u32, 0x000a_bc01);
        assert_eq!(again_flag(0x0102_0304, 0) as u32, 0x0203_0400);
    }

    #[test]
    fn the_reach_is_the_float_product() {
        let reach = (REACH as f64 * REACH as f64) as f32;
        assert_eq!(reach.to_bits(), 0x3f9a_e148);
    }
}
