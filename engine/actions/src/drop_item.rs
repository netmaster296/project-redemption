//! CSWSCreature::AIActionDropItem: a creature putting an item down
//! (ActionPutDownItem and the inventory screen's drop: AddDropItemActions).
//!
//! The node: the item (object 0), the point (floats 1-3) and the gold flag (int 4: a gold item
//! its stack taken from the creature's gold).
//!
//! - the activity reset; the player the creature is (GetSWSMessage and
//! GetClientObjectByObjectId: its id goes in the drop's cancel and done messages)
//! - a dead creature, or a party member below 1 hit point, cancels (DropCancel to the player)
//! clears the facing flag and fails
//! - an item the creature holds is in the creature's repository
//! one in a container the creature holds, in the container's; an
//! item held by anyone else cancels, clears the flag and fails. With no item there is no
//! repository (the run fails at its end)
//! - farther than 1.1 m from the point (its squared distance against 1.1 * 1.1 stored): the
//! drop goes back to the head behind a facing action at the point and a run (over 2 m:
//! closer, the run flag is an uninitialized local, left to the game) to 1 m short of it; done
//! - the first run in reach sets the flag and puts the drop back behind the working animation
//! (0x274b for a point at or below 1.0 high, 0x274c above; 1.5 s) and the facing action; done
//! - the second clears the flag; an item of the creature's own (not gold) is taken out (an open
//! container's screen closed first), put in the area at the point and the player told; gold
//! is taken off the creature and the item let go and put down; done. Anything else cancels and
//! fails.

use crate::interact::{Call, Checked, Decline, Flag, INVALID, MoveToPoint, Node, Outcome, Param, add, dot, dying, kind, normalize, scale, sub, to_front};
use crate::lock::LockWorld;

/// Within this of the point the creature drops the item.
const REACH: f32 = 1.1;
/// Farther than this (squared) the walk runs.
const RUN_SQUARED: f64 = 4.0;
/// The working animations (a low point, a high one), their speed and length.
pub const LOW_ANIMATION: i32 = 0x274b;
pub const HIGH_ANIMATION: i32 = 0x274c;
const ANIMATION_SPEED: f32 = 1.0;
const ANIMATION_SECONDS: f32 = 1.5;

/// What AIActionDropItem reads beyond the lock handlers' world.
pub trait DropWorld: LockWorld {
    /// CServerExoApp::GetSWSMessage and GetClientObjectByObjectId(id): the player's id (the
    /// client object's +4) when both are there.
    fn drop_client(&mut self, id: u32) -> Checked<Option<u32>>;
    /// GetItemByGameObjectID(item)'s possessor, None without the item.
    fn item_possessor(&mut self, item: u32) -> Checked<Option<u32>>;
    /// on the creature `id` is there.
    fn has_repository(&mut self, id: u32) -> Checked<bool>;
    /// The item's own repository is there (a container).
    fn item_has_repository(&mut self, item: u32) -> Checked<bool>;
    /// The client object of `id`'s block's first word (the container the player has
    /// open), None without the block. Decline without the client object (the engine reads
    /// through it).
    fn open_container(&mut self, id: u32) -> Checked<Option<u32>>;
}

/// CSWSCreature::AIActionDropItem.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn ai_action_drop_item<W: DropWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    world.call(Call::ResetActivity { id: me, n: 2 })?;
    let item = node.object(0);
    let point = [node.float(1), node.float(2), node.float(3)];
    let gold = node.int(4);
    let player = world.drop_client(me)?;
    let fail = |world: &mut W, clear: bool, address: u32, test: &'static str| -> Checked<Outcome> {
        if let Some(p) = player {
            world.call(Call::DropCancel { id: p, item })?;
        }
        if clear {
            world.call(Call::SetFlag { id: me, flag: Flag::Faced, value: 0 })?;
        }
        crate::interact::refuse(world, address, test)
    };
    if world.dead(me)? || dying(world, me)? {
        return fail(world, true, 0x5d02cb, "AIActionDropItem: the creature is dead (GetDead) or a party member below 1 hit point (GetCurrentHitPoints(0))");
    }
    let (mut mine, mut repository) = (false, false);
    if let Some(possessor) = world.item_possessor(item)? {
        if possessor == me {
            mine = true;
            repository = world.has_repository(me)?;
        } else {
            match world.item_possessor(possessor)? {
                Some(owner) if owner == me => {
                    mine = true;
                    repository = world.item_has_repository(possessor)?;
                }
                None => return fail(world, true, 0x5d014f, "AIActionDropItem: the item's holder is not the creature and not an item (GetItemByGameObjectID)"),
                Some(_) => return fail(world, true, 0x5d0284, "AIActionDropItem: the item is in a bag the creature does not hold"),
            }
        }
    }
    let me_object = world.object(me)?.ok_or(Decline)?;
    let away = sub(me_object.position, point);
    let d = dot(away, away);
    let reach = (REACH as f64 * REACH as f64) as f32;
    let again = vec![Param::Object(item), Param::Float(point[0]), Param::Float(point[1]), Param::Float(point[2]), Param::Int(gold)];
    let face = point.iter().map(|&f| Param::Float(f)).collect::<Vec<_>>();
    if reach < d {
        // `fcomp 4.0; test ah, 1; jne`: the run flag is only set from 2 m out.
        if !(d as f64 >= RUN_SQUARED) {
            return Err(Decline);
        }
        to_front(world, kind::DROP_ITEM, node.group, again)?;
        to_front(world, kind::CHANGE_FACING_POINT, node.group, face)?;
        let goal = add(point, scale(normalize(sub(me_object.position, point)), 1.0));
        let mv = MoveToPoint::run_to(node.group, goal, me_object.area, INVALID, 0.0);
        world.call(Call::AddMoveToFront { object: me, mv })?;
        return Ok(Outcome::Complete);
    }
    if world.flag(me, Flag::Faced)? == 0 {
        // `fcomp 1.0; test ah, 0x41; jne`: the low animation unless the point is above 1.0.
        let animation = if point[2] as f64 > 1.0 { HIGH_ANIMATION } else { LOW_ANIMATION };
        to_front(world, kind::DROP_ITEM, node.group, again)?;
        to_front(world, kind::PLAY_ANIMATION, node.group, vec![Param::Int(animation), Param::Float(ANIMATION_SPEED), Param::Float(ANIMATION_SECONDS), Param::Int(1)])?;
        to_front(world, kind::CHANGE_FACING_POINT, node.group, face)?;
        world.call(Call::SetFlag { id: me, flag: Flag::Faced, value: 1 })?;
        return Ok(Outcome::Complete);
    }
    world.call(Call::SetFlag { id: me, flag: Flag::Faced, value: 0 })?;
    if repository {
        if mine && gold == 0 {
            if world.item_has_repository(item)? && world.open_container(me)? == Some(item) {
                world.call(Call::CloseItemInventory { item, opener: me })?;
            }
            if world.remove_item(me, item)? {
                return put_down(world, item, point, player);
            }
        }
        if gold == 1 {
            let amount = world.stack_size(item)?;
            world.call(Call::TakeGold { id: me, amount: amount as u32 })?;
            world.call(Call::ReleaseItem { item })?;
            return put_down(world, item, point, player);
        }
    }
    fail(world, false, 0x5d0851, "AIActionDropItem: nothing to drop (the creature has no repository, the item is not its own, RemoveItem failed, or neither the item nor gold)")
}

/// The item put in the dropper's area at the point, the player told; done.
fn put_down<W: DropWorld + ?Sized>(world: &mut W, item: u32, position: [f32; 3], player: Option<u32>) -> Checked<Outcome> {
    world.call(Call::AddItemToArea { item, position })?;
    if let Some(p) = player {
        world.call(Call::ItemDroppedMessage { id: p, item })?;
    }
    Ok(Outcome::Complete)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reach_is_the_float_product() {
        // 1.1f32 * 1.1f32 in double precision, stored: 1.21000004.
        let reach = (REACH as f64 * REACH as f64) as f32;
        assert_eq!(reach.to_bits(), 0x3f9a_e148);
    }
}
