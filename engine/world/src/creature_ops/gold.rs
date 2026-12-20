//! A creature's gold, components and chemicals, their feedback, TransferGold and
//! SendFeedbackMessage, over [`Counters`].
//!
//! The feedback goes only when `feedback` is 1 and the counter moved: SendFeedbackMessage(kind
//! a new CSWCCMessageData with integer 0 the change), which sends CC kind 0xb (tsl-net's
//! `cc::build(0xb,..)`, the feedback sub-kind in integer 9) to the creature's player.

use super::{Answer, INVALID, Message};

/// The counters' cap (0x3b9ac9ff).
pub const COUNTER_MAX: i32 = 999_999_999;
/// The feedback messages (SendFeedbackMessage's first argument).
pub const FEEDBACK_GOLD_GAINED: u16 = 0x94;
pub const FEEDBACK_GOLD_LOST: u16 = 0x95;
pub const FEEDBACK_COMPONENTS: u16 = 0xe9;
pub const FEEDBACK_CHEMICALS: u16 = 0xea;
/// SendFeedbackMessage's CC kind and the integer it puts the message in.
pub const FEEDBACK_KIND: u8 = 0xb;
pub const FEEDBACK_INDEX: usize = 9;
/// The credits item TransferGold makes.
pub const CREDITS_TEMPLATE: &[u8] = b"g_i_credits001";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counter {
    Components,
    Chemicals,
}

/// What TransferGold's target is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// answers null.
    Missing,
    /// AsSWSCreature answers.
    Creature,
    Placeable { flag_2a0: u32 },
    Item { base_70: u32 },
    /// None of those.
    Other,
}

/// The calls the counters make, for the creature whose function it is.
pub trait Counters {
    /// The creature's id (+4).
    fn id(&mut self) -> Answer<u32>;
    /// CSWSCreature::GetGold.
    fn gold(&mut self) -> Answer<i32>;
    /// CSWSCreature::SetGold(amount).
    fn set_gold(&mut self, amount: i32) -> Answer<()>;
    /// : the creature is in the party (its counters are the party table's).
    fn in_party(&mut self) -> Answer<u32>;
    fn own(&mut self, c: Counter) -> Answer<i32>;
    fn set_own(&mut self, c: Counter, value: i32) -> Answer<()>;
    fn party(&mut self, c: Counter) -> Answer<i32>;
    fn set_party(&mut self, c: Counter, value: i32) -> Answer<()>;
    /// CServerExoApp::GetClientObjectByObjectId(the creature's id): the player's id (+4), None
    /// for no client.
    fn client_player_id(&mut self) -> Answer<Option<u32>>;
    /// CSWSMessage::SendServerToPlayerCCMessage(player id, kind, data, 0).
    fn send_cc(&mut self, player_id: u32, kind: u8, data: &Message) -> Answer<()>;
    /// `new CSWSItem(OBJECT_INVALID)` (0x30c bytes) and LoadFromTemplate(`template`) on it: its
    /// handle (the item's id).
    fn new_item(&mut self, template: &[u8]) -> Answer<u32>;
    /// The item's stack size written.
    fn set_stack_size(&mut self, item: u32, size: u32) -> Answer<()>;
    /// on the item.
    fn set_possessor(&mut self, item: u32, possessor: u32) -> Answer<()>;
    /// CSWSCreature::AddDropItemActions(item, location, 1): the location as passed.
    fn add_drop_item_actions(&mut self, item: u32, location: u32) -> Answer<()>;
    /// and its casts.
    fn target(&mut self, target: u32) -> Answer<Target>;
    fn add_to_repository(&mut self, item: u32) -> Answer<()>;
    /// CSWSObject::AddGiveItemActions(item, target, -1, 0) on the creature.
    fn add_give_item_actions(&mut self, item: u32, target: u32) -> Answer<()>;
    /// The item's deleting destructor.
    fn delete_item(&mut self, item: u32) -> Answer<()>;
}

pub fn send_feedback_message<C: Counters + ?Sized>(env: &mut C, message: u16, data: Option<Message>) -> Answer<()> {
    let Some(player) = env.client_player_id()? else { return Ok(()) };
    let data = data.unwrap_or_else(|| Message::new(0)).int(FEEDBACK_INDEX, message as u32);
    env.send_cc(player, FEEDBACK_KIND, &data)
}

/// The feedback of a change: integer 0 the change, when `feedback` is 1 and it isn't 0.
fn feedback_change<C: Counters + ?Sized>(env: &mut C, feedback: u32, change: i32, message: u16) -> Answer<()> {
    if feedback == 1 && change != 0 {
        send_feedback_message(env, message, Some(Message::new(0).int(0, change as u32)))?;
    }
    Ok(())
}

pub fn add_gold<C: Counters + ?Sized>(env: &mut C, amount: i32, feedback: u32) -> Answer<()> {
    let total = env.gold()?.wrapping_add(amount).min(COUNTER_MAX);
    let change = total.wrapping_sub(env.gold()?);
    env.set_gold(total)?;
    feedback_change(env, feedback, change, FEEDBACK_GOLD_GAINED)
}

pub fn remove_gold<C: Counters + ?Sized>(env: &mut C, amount: i32, feedback: u32) -> Answer<()> {
    let left = env.gold()?.wrapping_sub(amount).max(0);
    let change = env.gold()?.wrapping_sub(left);
    env.set_gold(left)?;
    feedback_change(env, feedback, change, FEEDBACK_GOLD_LOST)
}

pub fn counter<C: Counters + ?Sized>(env: &mut C, c: Counter) -> Answer<i32> {
    if env.in_party()? == 0 { env.own(c) } else { env.party(c) }
}

pub fn set_counter<C: Counters + ?Sized>(env: &mut C, c: Counter, value: i32) -> Answer<()> {
    let value = value.min(COUNTER_MAX);
    if env.in_party()? == 0 { env.set_own(c, value) } else { env.set_party(c, value) }
}

pub fn add_counter<C: Counters + ?Sized>(env: &mut C, c: Counter, amount: i32, feedback: u32) -> Answer<()> {
    let total = counter(env, c)?.wrapping_add(amount).min(COUNTER_MAX);
    let change = total.wrapping_sub(counter(env, c)?);
    set_counter(env, c, total)?;
    let message = match c {
        Counter::Components => FEEDBACK_COMPONENTS,
        Counter::Chemicals => FEEDBACK_CHEMICALS,
    };
    feedback_change(env, feedback, change, message)
}

pub fn transfer_gold<C: Counters + ?Sized>(env: &mut C, target: u32, location: u32, amount: u32) -> Answer<u32> {
    if amount == 0 {
        return Ok(0);
    }
    let mut amount = amount;
    if amount > env.gold()? as u32 {
        amount = env.gold()? as u32;
    }
    let item = env.new_item(CREDITS_TEMPLATE)?;
    env.set_stack_size(item, amount)?;
    let id = env.id()?;
    env.set_possessor(item, id)?;
    if target == INVALID {
        env.add_drop_item_actions(item, location)?;
        return Ok(1);
    }
    let given = match env.target(target)? {
        Target::Creature => {
            env.add_to_repository(item)?;
            remove_gold(env, amount as i32, 1)?;
            return Ok(1);
        }
        Target::Placeable { flag_2a0 } => flag_2a0 == 0,
        Target::Item { base_70 } => base_70 != 0,
        Target::Missing | Target::Other => false,
    };
    if given {
        env.add_give_item_actions(item, target)?;
        return Ok(1);
    }
    env.delete_item(item)?;
    Ok(0)
}

#[cfg(test)]
#[path = "gold_tests.rs"]
mod tests;
