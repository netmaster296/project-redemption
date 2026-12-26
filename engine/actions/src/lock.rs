//! CSWSObject::AIActionUnlockObject and AIActionLockObject (
//! action 0x27): a creature working a door's or placeable's lock with the Security skill.

use crate::interact::{
    Call, Checked, Decline, Flag, InteractWorld, MoveToPoint, Node, Object, Outcome, Param, ScriptEvent, dying, event_kind, kind, object_kind, post_script,
    script_event, to_front,
};

/// The Security skill's row in skills.2da.
pub const SECURITY: u8 = 6;

/// The working animations (at a door; at a placeable or anything else), their speed and length.
pub const DOOR_ANIMATION: i32 = 0x2790;
pub const PLACEABLE_ANIMATION: i32 = 0x2793;
const ANIMATION_SPEED: f32 = 1.0;
const ANIMATION_SECONDS: f32 = 1.5;

/// The GUI timing bar: 1.5 s, the unlock's and the lock's kinds.
const BAR_MS: u32 = 1500;
const BAR_UNLOCK: u8 = 7;
const BAR_LOCK: u8 = 8;

/// A trapped target whose reputation towards the creature is below this goes off.
const FRIENDLY: i32 = 90;

/// The voice chats: starting work, failing, succeeding.
const CHAT_START: u8 = 0x17;
const CHAT_FAIL: u8 = 0x18;
const CHAT_SUCCESS: u8 = 0x19;

/// The feedback messages: already locked or unlocked, key required, unlocked.
const FEEDBACK_UNLOCKED_ALREADY: u32 = 0xe;
const FEEDBACK_LOCKED_ALREADY: u32 = 0xd;
const FEEDBACK_KEY_REQUIRED: u32 = 0xf;

/// The skill broadcast's first and last integer (the Security skill's message).
const SKILL_MESSAGE: i32 = 0x149;

/// What the lock handlers read beyond `InteractWorld`.
pub trait LockWorld: InteractWorld {
    /// The object's lock and trap (None: neither a door nor a placeable).
    fn lock(&mut self, id: u32) -> Checked<Option<crate::interact::Lock>>;
    /// CSWSObject::GetReputation(towards, 0) on `of`.
    fn reputation(&mut self, of: u32, towards: u32) -> Checked<i32>;
    /// on the creature `id`: the target already locked as `want`
    /// says, or a key the creature carries sets it (an event 0x10 for a key the lock removes
    /// feedback 0x10). Whether it is now as wanted.
    fn try_key(&mut self, id: u32, target: u32, want: u32) -> Checked<bool>;
    /// CSWSCreatureStats::GetSkillRank(skill, 0, 0) for the creature `id`, sign-extended.
    fn skill_rank(&mut self, id: u32, skill: u8) -> Checked<i32>;
    /// CServerExoApp::GetItemByGameObjectID(item) is there, and the bonus its active property
    /// `property` gives (CSWSItem::GetActiveProperty: its +6 when its is 0xff or a bit of
    /// the item's; else 0).
    fn security_item(&mut self, item: u32, property: u32) -> Checked<(bool, u32)>;
    fn unlock_dc(&mut self, id: u32, door: bool) -> Checked<u8>;
    /// CSWPartyTable::GetIsLeader(id).
    fn is_leader(&mut self, id: u32) -> Checked<bool>;
    /// CSWSCreatureStats::GetLevel(0) of the creature `id`.
    fn level(&mut self, id: u32) -> Checked<u8>;
    /// on the creature `id` and CItemRepository::GetItemInRepository(item, 1).
    fn item_in_repository(&mut self, id: u32, item: u32) -> Checked<bool>;
    /// An item's stack size.
    fn stack_size(&mut self, item: u32) -> Checked<i32>;
    /// CSWSCreature::RemoveItem(item, 1, 1, 0) on the creature `id`: whether it did.
    fn remove_item(&mut self, id: u32, item: u32) -> Checked<bool>;
}

/// The creature's handler flags back to 0 (and its timing bar stopped, `stop`).
fn reset<W: LockWorld + ?Sized>(world: &mut W, me: u32, stop: bool, flags: &[Flag]) -> Checked<()> {
    if stop {
        world.call(Call::StopTimingBar { id: me })?;
    }
    for &flag in flags {
        world.call(Call::SetFlag { id: me, flag, value: 0 })?;
    }
    Ok(())
}

/// The facing action at the head: 0x13 at a door or placeable, 0x31 at the use point.
fn face<W: LockWorld + ?Sized>(world: &mut W, group: u16, target: &Object, point: [f32; 3]) -> Checked<()> {
    if matches!(target.kind, object_kind::DOOR | object_kind::PLACEABLE) {
        to_front(world, kind::CHANGE_FACING_OBJECT, group, vec![Param::Object(target.id)])
    } else {
        to_front(world, kind::CHANGE_FACING_POINT, group, point.iter().map(|&f| Param::Float(f)).collect())
    }
}

/// Away from the target: the action again at the head, behind the facing action and a run to
/// the use point (the target's area); done.
fn walk<W: LockWorld + ?Sized>(world: &mut W, me: u32, group: u16, target: &Object, again: (u32, Vec<Param>)) -> Checked<Outcome> {
    let (point, range) = world.use_range(me, target.id)?;
    to_front(world, again.0, group, again.1)?;
    face(world, group, target, point)?;
    world.call(Call::AddMoveToFront { object: me, mv: MoveToPoint::run_to(group, point, target.area, target.id, range) })?;
    Ok(Outcome::Complete)
}

/// The working animation (0x2790 at a door, 0x2793 at a placeable) at the head behind the
/// action again.
fn animate<W: LockWorld + ?Sized>(world: &mut W, group: u16, animation: i32, again: (u32, Vec<Param>)) -> Checked<()> {
    to_front(world, again.0, group, again.1)?;
    to_front(world, kind::PLAY_ANIMATION, group, vec![Param::Int(animation), Param::Float(ANIMATION_SPEED), Param::Float(ANIMATION_SECONDS), Param::Int(1)])
}

/// The Security roll: 20 (and "taken") out of combat, a d20 in it.
fn roll<W: LockWorld + ?Sized>(world: &mut W, in_combat: bool) -> Checked<(i32, i32)> {
    if in_combat { Ok((world.rand()? % 20 + 1, 0)) } else { Ok((20, 1)) }
}

/// The skill broadcast's integer 5: 1 a success under 60; for a failure 0, or 3 / 5 when the 20
/// was taken (5 for a DC of 60 or more); a success of 60 or more (or a taken success) sets none.
fn result(total: i32, dc: i32, taken: i32) -> Option<i32> {
    if total < dc || 59 < dc {
        if taken == 0 || dc <= total {
            (total < dc).then_some(0)
        } else if dc < 60 {
            Some(3)
        } else {
            Some(5)
        }
    } else {
        Some(1)
    }
}

/// The lock's skill broadcast (Lock's: like the unlock's but with no result for a DC of 60 or
/// more: its test is only `total < dc`).
fn lock_result(total: i32, dc: i32, taken: i32) -> Option<i32> {
    if total < dc {
        if taken == 0 || dc <= total { (total < dc).then_some(0) } else { Some(3) }
    } else {
        Some(1)
    }
}

/// The tunneler (or any item the unlock names) used: one off its stack, or the item removed
/// (the client told, its destroy event posted).
pub fn use_up<W: LockWorld + ?Sized>(world: &mut W, me: u32, item: u32) -> Checked<()> {
    if !world.item_in_repository(me, item)? {
        return Ok(());
    }
    let stack = world.stack_size(item)?;
    if stack < 2 {
        // The item's (its CSWSObject part's id) is the id it was found by.
        if world.remove_item(me, item)? {
            if world.has_client_object(me)? {
                world.call(Call::DestroyItemMessage { id: me, item })?;
            }
            world.call(Call::Event { caller: me, object: item, kind: event_kind::DESTROY_OBJECT, script: None, absolute: false })?;
        }
    } else {
        world.call(Call::SetStackSize { item, size: (stack - 1) as u32 })?;
    }
    Ok(())
}

/// CSWSObject::AIActionUnlockObject: the node's target (object 0), the item used
/// (object 1) and its property (int 2).
pub fn ai_action_unlock_object<W: LockWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    let flags = [Flag::UnlockAnimated, Flag::Faced];
    let creature = world.creature(me)?;
    let is_creature = creature.is_some();
    let down = is_creature && dying(world, me)?;
    if world.dead(me)? || down {
        if is_creature {
            reset(world, me, true, &flags)?;
        }
        return crate::interact::refuse(world, 0x5dba5e, "AIActionUnlockObject: the object is dead (GetDead) or a party member below 1 hit point");
    }
    if is_creature {
        world.call(Call::ResetActivity { id: me, n: 2 })?;
    }
    let target_id = node.object(0);
    let item = node.object(1);
    let property = node.word(2);
    let Some(target) = world.object(target_id)? else {
        if is_creature {
            reset(world, me, true, &flags)?;
        }
        return crate::interact::refuse(world, 0x5dbb88, "AIActionUnlockObject: the target is not a game object");
    };
    let again = || {
        let mut params = vec![Param::Object(target_id), Param::Object(item)];
        if property != 0 {
            params.push(Param::Int(property as i32));
        }
        (kind::UNLOCK_OBJECT, params)
    };
    if is_creature {
        if !world.in_use_range(me, target_id, 0.0)? {
            return walk(world, me, node.group, &target, again());
        }
        if world.flag(me, Flag::Faced)? == 0 {
            world.call(Call::SetFlag { id: me, flag: Flag::Faced, value: 1 })?;
            let (point, _) = world.use_range(me, target_id)?;
            let (k, p) = again();
            to_front(world, k, node.group, p)?;
            face(world, node.group, &target, point)?;
            if world.rand()? % 100 < 20 {
                world.call(Call::VoiceChat { id: me, chat: CHAT_START })?;
            }
            return Ok(Outcome::Complete);
        }
    }
    if is_creature && world.flag(me, Flag::UnlockAnimated)? == 0 {
        world.call(Call::SetFlag { id: me, flag: Flag::UnlockAnimated, value: 1 })?;
        world.call(Call::FacingHook(target_id))?;
        let animation = if target.kind == object_kind::DOOR { DOOR_ANIMATION } else { PLACEABLE_ANIMATION };
        animate(world, node.group, animation, again())?;
        world.call(Call::StartTimingBar { id: me, ms: BAR_MS, kind: BAR_UNLOCK })?;
        return Ok(Outcome::Complete);
    }
    let lock = world.lock(target.id)?;
    let my_faction = || creature.map_or(0, |c| c.faction);
    // A trapped target that doesn't like the creature goes off.
    if let Some(l) = lock.filter(|l| l.trap != 0 && is_creature)
        && world.reputation(target.id, me)? < FRIENDLY
        && l.faction != my_faction()
    {
        post_script(world, me, target_id, ScriptEvent::new(script_event::TRAP_TRIGGERED))?;
        world.call(Call::StopTimingBar { id: me })?;
        for flag in flags {
            world.call(Call::SetFlag { id: me, flag, value: 0 })?;
        }
        return if l.door {
            crate::interact::refuse(world, 0x5dc5aa, "AIActionUnlockObject: a trapped door that dislikes the creature went off (OnTrapTriggered)")
        } else {
            crate::interact::refuse(world, 0x5dc3cf, "AIActionUnlockObject: a trapped placeable that dislikes the creature went off (OnTrapTriggered)")
        };
    }
    if is_creature && world.try_key(me, target.id, 0)? {
        match lock {
            Some(l) if l.door => world.call(Call::OpenDoor { door: target.id, opener: me })?,
            Some(_) => to_front(world, kind::USE_OBJECT, node.group, vec![Param::Object(target.id)])?,
            None => {}
        }
        reset(world, me, true, &flags)?;
        return Ok(Outcome::Complete);
    }
    if is_creature && !world.in_use_range(me, target_id, 0.0)? {
        reset(world, me, true, &flags)?;
        return Ok(Outcome::Complete);
    }
    let mut done = false;
    if let Some(l) = lock {
        if l.locked == 0 {
            if is_creature {
                world.call(Call::Feedback { id: me, message: FEEDBACK_UNLOCKED_ALREADY, object: None })?;
                reset(world, me, true, &flags)?;
            }
            return if l.door {
                crate::interact::refuse(world, 0x5dcc20, "AIActionUnlockObject: the door is not locked")
            } else {
                crate::interact::refuse(world, 0x5dc812, "AIActionUnlockObject: the placeable is not locked")
            };
        }
        if l.key_required != 0 {
            post_script(world, me, target_id, ScriptEvent::new(script_event::FAIL_TO_OPEN))?;
            if is_creature {
                world.call(Call::Feedback { id: me, message: FEEDBACK_KEY_REQUIRED, object: None })?;
                reset(world, me, true, &flags)?;
                world.call(Call::SkillData { id: me, objects: vec![me, target_id], integers: [SKILL_MESSAGE, 0, 0, 0, 0, 5, SKILL_MESSAGE].map(Some).to_vec() })?;
                world.call(Call::VoiceChat { id: me, chat: CHAT_FAIL })?;
            }
            return if l.door {
                crate::interact::refuse(world, 0x5dcef7, "AIActionUnlockObject: the door needs its key (KeyRequired): OnFailToOpen posted")
            } else {
                crate::interact::refuse(world, 0x5dcae9, "AIActionUnlockObject: the placeable needs its key (KeyRequired): OnFailToOpen posted")
            };
        }
        if target.id == me {
            world.call(Call::SetLocked { target: target.id, door: l.door, locked: 0 })?;
            if l.door {
                world.call(Call::OpenDoor { door: target.id, opener: me })?;
            }
            done = true;
        }
    }
    // The roll, the rank, the DC (uninitialized when the target is neither a door nor a
    // placeable: None).
    let mut skill = None;
    let mut dc = None;
    let mut found_item = false;
    if let Some(c) = creature {
        let (d20, taken) = roll(world, c.in_combat)?;
        let rank = world.skill_rank(me, SECURITY)?;
        let (exists, bonus) = world.security_item(item, property)?;
        found_item = exists;
        let rank = rank + bonus as i32;
        skill = Some((d20, rank, taken));
        if let Some(l) = lock {
            let raw = world.unlock_dc(target.id, l.door)?;
            let value = if raw < 1 { 1 } else { raw as i32 };
            dc = Some(value);
            world.unlock_roll(target.id, d20, taken != 0, rank, value);
            if value <= d20 + rank {
                world.call(Call::SetLocked { target: target.id, door: l.door, locked: 0 })?;
                if l.door {
                    world.call(Call::OpenDoor { door: target.id, opener: me })?;
                } else {
                    let pc = c.pc;
                    if pc || world.is_leader(me)? {
                        to_front(world, kind::USE_OBJECT, node.group, vec![Param::Object(target.id)])?;
                    }
                }
                done = true;
            }
        }
    }
    if !done {
        if is_creature {
            world.call(Call::VoiceChat { id: me, chat: CHAT_FAIL })?;
        }
    } else {
        world.call(Call::Event { caller: me, object: target_id, kind: event_kind::UNLOCK_OBJECT, script: None, absolute: false })?;
        post_script(world, me, target.id, ScriptEvent::new(script_event::UNLOCKED))?;
        if is_creature && world.rand()? % 100 < 20 {
            world.call(Call::VoiceChat { id: me, chat: CHAT_SUCCESS })?;
        }
        if creature.is_some_and(|c| c.party) {
            let player = world.player_creature()?.ok_or(Decline)?;
            let level = world.level(player)? as i32;
            // `cmp dc, level + 20; jge`: the DC (uninitialized without a lock) against it.
            let dc = dc.ok_or(Decline)?;
            let xp = if dc < level + 20 { level * 5 } else { level * 10 };
            world.call(Call::GiveXp { xp: xp as u32 })?;
        }
    }
    if !done {
        let event = ScriptEvent { kind: script_event::FAIL_TO_OPEN, integers: vec![1], ..ScriptEvent::default() };
        world.call(Call::Event { caller: me, object: target_id, kind: event_kind::SCRIPT, script: Some(event), absolute: true })?;
    }
    if let Some((d20, rank, taken)) = skill {
        let total = d20 + rank;
        let integers = vec![
            Some(SKILL_MESSAGE),
            Some(d20),
            Some(rank),
            dc,
            Some(taken),
            dc.and_then(|dc| result(total, dc, taken)),
            Some(SKILL_MESSAGE),
        ];
        world.call(Call::SkillData { id: me, objects: vec![me, target_id], integers })?;
        if found_item {
            use_up(world, me, item)?;
        }
    }
    reset(world, me, is_creature, if is_creature { &flags } else { &[] })?;
    Ok(Outcome::Complete)
}

/// CSWSObject::AIActionLockObject: the node's target (object 0).
pub fn ai_action_lock_object<W: LockWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    let flags = [Flag::LockAnimated];
    let creature = world.creature(me)?;
    let is_creature = creature.is_some();
    let target_id = node.object(0);
    // The engine reads the target without a null check, and its working animation is an
    // uninitialized local for a target that is neither a door nor a placeable: left to the game.
    let target = world.object(target_id)?;
    if target.is_none() || target.is_some_and(|t| !matches!(t.kind, object_kind::DOOR | object_kind::PLACEABLE)) {
        return Err(Decline);
    }
    let down = is_creature && dying(world, me)?;
    if world.dead(me)? || down {
        if is_creature {
            reset(world, me, true, &flags)?;
        }
        return crate::interact::refuse(world, 0x5ddba1, "AIActionLockObject: the object is dead (GetDead) or a party member below 1 hit point");
    }
    if is_creature {
        world.call(Call::ResetActivity { id: me, n: 2 })?;
    }
    let target = target.ok_or(Decline)?;
    let again = || (kind::LOCK_OBJECT, vec![Param::Object(target_id)]);
    if is_creature && !world.in_use_range(me, target_id, 0.0)? {
        return walk(world, me, node.group, &target, again());
    }
    if is_creature && world.flag(me, Flag::LockAnimated)? == 0 {
        world.call(Call::SetFlag { id: me, flag: Flag::LockAnimated, value: 1 })?;
        let animation = if target.kind == object_kind::DOOR { DOOR_ANIMATION } else { PLACEABLE_ANIMATION };
        animate(world, node.group, animation, again())?;
        world.call(Call::StartTimingBar { id: me, ms: BAR_MS, kind: BAR_LOCK })?;
        return Ok(Outcome::Complete);
    }
    if is_creature && world.try_key(me, target.id, 1)? {
        reset(world, me, true, &flags)?;
        return Ok(Outcome::Complete);
    }
    if is_creature && !world.in_use_range(me, target_id, 0.0)? {
        reset(world, me, true, &flags)?;
        return Ok(Outcome::Complete);
    }
    let lock = world.lock(target.id)?;
    let mut done = false;
    if let Some(l) = lock {
        if l.locked != 0 {
            if is_creature {
                world.call(Call::Feedback { id: me, message: FEEDBACK_LOCKED_ALREADY, object: Some(target.id) })?;
                reset(world, me, true, &flags)?;
            }
            return if l.door {
                crate::interact::refuse(world, 0x5de54b, "AIActionLockObject: the door is already locked")
            } else {
                crate::interact::refuse(world, 0x5de24a, "AIActionLockObject: the placeable is already locked")
            };
        }
        if l.key_required != 0 {
            post_script(world, me, target_id, ScriptEvent::new(script_event::FAIL_TO_OPEN))?;
            if is_creature {
                world.call(Call::Feedback { id: me, message: FEEDBACK_KEY_REQUIRED, object: None })?;
                reset(world, me, true, &flags)?;
            }
            return if l.door {
                crate::interact::refuse(world, 0x5de6ad, "AIActionLockObject: the door needs its key (KeyRequired): OnFailToOpen posted")
            } else {
                crate::interact::refuse(world, 0x5de3ac, "AIActionLockObject: the placeable needs its key (KeyRequired): OnFailToOpen posted")
            };
        }
        if target.id == me {
            world.call(Call::SetLocked { target: target.id, door: l.door, locked: 1 })?;
            done = true;
        }
    }
    let mut skill = None;
    let mut dc = None;
    if let Some(c) = creature {
        let (d20, taken) = roll(world, c.in_combat)?;
        let rank = world.skill_rank(me, SECURITY)?;
        skill = Some((d20, rank, taken));
        if let Some(l) = lock {
            let value = if l.close_dc == 0 { 1 } else { l.close_dc as i32 };
            dc = Some(value);
            if value <= d20 + rank {
                world.call(Call::SetLocked { target: target.id, door: l.door, locked: 1 })?;
                done = true;
            }
        }
    }
    if done {
        world.call(Call::Event { caller: me, object: target_id, kind: event_kind::LOCK_OBJECT, script: None, absolute: false })?;
        post_script(world, me, target.id, ScriptEvent::new(script_event::LOCKED))?;
    }
    if let Some((d20, rank, taken)) = skill {
        let total = d20 + rank;
        let integers = vec![Some(SKILL_MESSAGE), Some(d20), Some(rank), dc, Some(taken), dc.and_then(|dc| lock_result(total, dc, taken)), Some(SKILL_MESSAGE)];
        world.call(Call::SkillData { id: me, objects: vec![me], integers })?;
    }
    reset(world, me, is_creature, if is_creature { &flags } else { &[] })?;
    Ok(Outcome::Complete)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_skill_results_follow_the_branches() {
        // Unlock: a success under 60 is 1; a failure 0 (rolled) or 3 / 5 (taken).
        assert_eq!(result(25, 20, 1), Some(1));
        assert_eq!(result(15, 20, 0), Some(0));
        assert_eq!(result(15, 20, 1), Some(3));
        assert_eq!(result(15, 70, 1), Some(5));
        // A DC of 60 or more met: nothing set.
        assert_eq!(result(65, 60, 0), None);
        assert_eq!(result(65, 60, 1), None);
        // Lock: no 60 rule.
        assert_eq!(lock_result(65, 60, 0), Some(1));
        assert_eq!(lock_result(15, 20, 1), Some(3));
        assert_eq!(lock_result(15, 20, 0), Some(0));
    }
}
