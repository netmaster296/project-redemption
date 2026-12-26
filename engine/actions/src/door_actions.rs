//! Closing (0x15). The same dead-or-dying test (failing with nothing called) and stand. The run
//! flag defaults to 0. Anything that isn't a game object fails; a creature needs a door or a
//! placeable; GetUseRange(target, 0, 0); out of range the action again in a new group and a
//! walk in the node's group (no wait or facing); in range, or for an object that isn't a
//! creature, the facing hook, AI event 6 (close) and the half-second wait.

use tsl_walkmesh::Vec3;

use crate::interact::{Call, Checked, Decline, GROUP_CURRENT, GROUP_NEW, INVALID, MoveToPoint, Node, Outcome, Param, ScriptEvent, dying, event_kind, kind, post_script, refuse, script_event, to_front};
use crate::lock::LockWorld;
use crate::object_ai::ObjectAiWorld;

/// The fields these handlers write.
pub mod field {
    use crate::field::Field;
    /// CSWSObject : the open's first in-range run is behind it.
    pub const DOOR_OPENING: Field = Field::creature(0x218);
    /// CSWSCreature : the door saber's animation started.
    pub const SABER_STARTED: Field = Field::creature(0x10b0);
}

/// The action types these handlers queue that tsl-nwscript's `kind` doesn't name.
pub const DOOR_SABER: u32 = 0x43;
/// AI events: a door closed (6), opened (7), unlocked (0xc).
pub const EVENT_CLOSE: u32 = 6;
pub const EVENT_OPEN: u32 = 7;
/// A closed door's animation.
pub const DOOR_CLOSED: u32 = 0x2726;
/// The wait both handlers queue behind the door's event, and the open's wait at a locked
/// PreciseUse door.
pub const DOOR_WAIT: f32 = 0.5;
/// The door saber's animation, its speed and seconds, its timing bar (ms, kind), the feedback
/// for a door that isn't locked and the voice chats.
pub const SABER_ANIMATION: i32 = 0x28bd;
pub const SABER_SECONDS: f32 = 2.0;
pub const SABER_BAR_MS: u32 = 2000;
pub const SABER_BAR_KIND: u8 = 9;
pub const FEEDBACK_NOT_LOCKED: u32 = 0xe;
pub const CHAT_OPENED: u8 = 0x19;
pub const CHAT_NOT_OPENED: u8 = 0x18;
/// The hand slots the door saber powers (CSWInventory slot bits).
pub const SLOT_RIGHT: u32 = 0x10;
pub const SLOT_LEFT: u32 = 0x20;

/// What the door actions read beyond `LockWorld` and `ObjectAiWorld`, in the game's terms.
pub trait DoorWorld: LockWorld + ObjectAiWorld {
    fn door_state(&mut self, id: u32) -> Checked<Option<(u32, u32)>>;
    /// CSWSCreature::GetIsInUseRange(target, range, 0, flag) for the creature `id`.
    fn in_use_range_flag(&mut self, id: u32, target: u32, range: f32, flag: u32) -> Checked<bool>;
    /// CSWSCreature::GetUseRange(target, point, range, 0, flag): the point (zeros where it writes
    /// none) and the range.
    fn use_range_flag(&mut self, id: u32, target: u32, flag: u32) -> Checked<(Vec3, f32)>;
    /// CSWInventory::GetItemInSlot(slot) on the creature's inventory when its base item
    /// (CSWItem::GetBaseItem) has set: the item; None otherwise.
    fn powered_weapon(&mut self, id: u32, slot: u32) -> Checked<Option<u32>>;
    /// Whether the target door/object is plot-protected (defaults to false for backwards compatibility).
    fn is_plot(&mut self, _id: u32) -> Checked<bool> {
        Ok(false)
    }
}

/// The handlers' "dead or dying" as the CSWSObject handlers ask it: AsSWSCreature, a party member
/// below 1 hit point, then GetDead.
fn down<W: DoorWorld + ?Sized>(world: &mut W, me: u32) -> Checked<bool> {
    let creature = world.creature(me)?.is_some();
    let down = creature && dying(world, me)?;
    Ok(world.dead(me)? || down)
}

/// The run flag the node carries: word 1 when there are two words and it is not 0.
fn run_flag(node: &Node, default: u32) -> u32 {
    if node.count() > 1 && node.word(1) != 0 { node.word(1) } else { default }
}

/// The walk the door handlers queue: to `point` in `area`, `target` the object walked to, `run`
/// as its run flag, within `range`; everything else 0.
fn walk(group: u16, point: Vec3, area: u32, target: u32, run: u32, range: f32) -> MoveToPoint {
    MoveToPoint { run, ..MoveToPoint::run_to(group, point, area, target, range) }
}

fn set_opening<W: DoorWorld + ?Sized>(world: &mut W, me: u32, value: u32) -> Checked<()> {
    world.call(Call::Store { id: me, field: field::DOOR_OPENING, value })
}

/// The event both handlers end with: the door's AI event, then a half-second wait at the head
/// in the node's group.
fn door_event<W: DoorWorld + ?Sized>(world: &mut W, me: u32, door: u32, event: u32, group: u16) -> Checked<Outcome> {
    world.call(Call::Event { caller: me, object: door, kind: event, script: None, absolute: false })?;
    to_front(world, kind::WAIT, group, vec![Param::Float(DOOR_WAIT)])?;
    Ok(Outcome::Complete)
}

/// The trap test the open and the door saber make in range: a trapped door whose reputation
/// towards `me` is below 90 and whose faction isn't the creature's.
fn trap_goes_off<W: DoorWorld + ?Sized>(world: &mut W, me: u32, door: u32) -> Checked<bool> {
    let Some(lock) = world.lock(door)? else { return Ok(false) };
    if lock.trap == 0 || world.reputation(door, me)? >= 90 {
        return Ok(false);
    }
    let faction = world.creature(me)?.ok_or(Decline)?.faction;
    Ok(lock.faction != faction)
}

/// The open.
pub fn ai_action_open_door<W: DoorWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    if down(world, me)? {
        set_opening(world, me, 0)?;
        return refuse(world, 0x5db16f, "AIActionOpenDoor: the user is dead (GetDead) or a party member below 1 hit point (GetCurrentHitPoints(0))");
    }
    let creature = world.creature(me)?.is_some();
    if creature {
        world.call(Call::ResetActivity { id: me, n: 2 })?;
    }
    let target = node.object(0);
    let flag = run_flag(node, 1);
    let Some(object) = world.object(target)? else {
        set_opening(world, me, 0)?;
        return refuse(world, 0x5db257, "AIActionOpenDoor: the target is not a game object (GetGameObject)");
    };
    if !creature {
        set_opening(world, me, 0)?;
        return door_event(world, me, target, EVENT_OPEN, node.group);
    }
    let Some((animation, precise_use)) = world.door_state(target)? else {
        set_opening(world, me, 0)?;
        return refuse(world, 0x5db2d9, "AIActionOpenDoor: the target is not a door (AsSWSDoor)");
    };
    let (point, range) = world.use_range(me, target)?;
    if animation != DOOR_CLOSED {
        return Ok(Outcome::Complete);
    }
    let mine = world.object(me)?.ok_or(Decline)?;
    let in_range = mine.area == object.area && world.in_use_range(me, target, 0.0)?;
    if !in_range {
        world.requeued(0x5db357, kind::OPEN_DOOR, target, "AIActionOpenDoor: out of the door's use range (GetIsInUseRange false, or the creature in another area): the open goes back to the head behind a walk to the door's use point");
        to_front(world, kind::OPEN_DOOR, GROUP_NEW, vec![Param::Object(target), Param::Int(flag as i32)])?;
        let locked = world.lock(target)?.is_some_and(|l| l.locked != 0);
        if precise_use != 0 && locked {
            to_front(world, kind::WAIT, GROUP_CURRENT, vec![Param::Float(DOOR_WAIT)])?;
            to_front(world, kind::CHANGE_FACING_OBJECT, GROUP_CURRENT, vec![Param::Object(target)])?;
        }
        world.call(Call::AddMoveToFront { object: me, mv: walk(GROUP_CURRENT, point, object.area, INVALID, flag, range) })?;
        set_opening(world, me, 1)?;
        return Ok(Outcome::Complete);
    }
    if trap_goes_off(world, me, target)? {
        post_script(world, me, target, ScriptEvent::new(script_event::TRAP_TRIGGERED))?;
        return refuse(world, 0x5db678, "AIActionOpenDoor: a trapped door that dislikes the creature went off (OnTrapTriggered)");
    }
    if !world.try_key(me, target, 0)? {
        post_script(world, me, target, ScriptEvent::new(script_event::FAIL_TO_OPEN))?;
        set_opening(world, me, 0)?;
        return refuse(world, 0x5db763, "AIActionOpenDoor: a locked door and no key: OnFailToOpen posted");
    }
    world.call(Call::FacingHook(target))?;
    if world.object_field(me, field::DOOR_OPENING)? == 0 {
        to_front(world, kind::OPEN_DOOR, GROUP_NEW, vec![Param::Object(target), Param::Int(flag as i32)])?;
        set_opening(world, me, 1)?;
        return Ok(Outcome::Complete);
    }
    set_opening(world, me, 0)?;
    door_event(world, me, target, EVENT_OPEN, node.group)
}

/// CSWSObject::AIActionCloseDoor.
pub fn ai_action_close_door<W: DoorWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    if down(world, me)? {
        return refuse(world, 0x5dad98, "AIActionCloseDoor: the user is dead (GetDead) or a party member below 1 hit point (GetCurrentHitPoints(0))");
    }
    let creature = world.creature(me)?.is_some();
    if creature {
        world.call(Call::ResetActivity { id: me, n: 2 })?;
    }
    let target = node.object(0);
    let flag = run_flag(node, 0);
    let Some(object) = world.object(target)? else { return refuse(world, 0x5dae5e, "AIActionCloseDoor: the target is not a game object (GetGameObject)") };
    if creature {
        if !object.door && !object.placeable {
            return refuse(world, 0x5daed0, "AIActionCloseDoor: a creature closes only a door or a placeable");
        }
        let (point, range) = world.use_range(me, target)?;
        let mine = world.object(me)?.ok_or(Decline)?;
        let in_range = mine.area == object.area && world.in_use_range(me, target, 0.0)?;
        if !in_range {
            world.requeued(0x5daf20, kind::CLOSE_DOOR, target, "AIActionCloseDoor: out of the use range (GetIsInUseRange false, or the creature in another area): the close goes back to the head behind a walk to the use point");
            to_front(world, kind::CLOSE_DOOR, GROUP_NEW, vec![Param::Object(target), Param::Int(flag as i32)])?;
            world.call(Call::AddMoveToFront { object: me, mv: walk(node.group, point, object.area, INVALID, flag, range) })?;
            return Ok(Outcome::Complete);
        }
    }
    world.call(Call::FacingHook(target))?;
    door_event(world, me, target, EVENT_CLOSE, node.group)
}

fn saber_reset<W: DoorWorld + ?Sized>(world: &mut W, me: u32, creature: bool) -> Checked<()> {
    if creature {
        world.call(Call::StopTimingBar { id: me })?;
        world.call(Call::Store { id: me, field: field::SABER_STARTED, value: 0 })?;
        world.call(Call::SetFlag { id: me, flag: crate::interact::Flag::Faced, value: 0 })?;
    }
    Ok(())
}

/// The door saber.
pub fn ai_action_door_saber<W: DoorWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    let creature = world.creature(me)?.is_some();
    if down(world, me)? {
        saber_reset(world, me, creature)?;
        return refuse(world, 0x5ded71, "the door saber: the user is dead (GetDead) or a party member below 1 hit point (GetCurrentHitPoints(0))");
    }
    if creature {
        world.call(Call::ResetActivity { id: me, n: 2 })?;
    }
    let target = node.object(0);
    let Some(object) = world.object(target)? else {
        saber_reset(world, me, creature)?;
        return refuse(world, 0x5dee93, "the door saber: the target is not a game object (GetGameObject)");
    };
    // The weapons are read through AsSWSCreature without a test: only a creature gets here in
    // the game.
    if !creature {
        return Err(Decline);
    }
    let mut has_saber = false;
    for slot in [SLOT_RIGHT, SLOT_LEFT] {
        if let Some(item) = world.powered_weapon(me, slot)? {
            has_saber = true;
            world.call(Call::PowerItem { item })?;
        }
    }
    if !has_saber {
        saber_reset(world, me, creature)?;
        return refuse(world, 0x5def00, "the door saber: the user does not hold a lightsaber");
    }
    world.call(Call::SetCombatState { id: me, a: 1, b: 2, c: 0 })?;
    let again = vec![Param::Object(target)];
    if !world.in_use_range_flag(me, target, 0.0, 1)? {
        let (point, range) = world.use_range_flag(me, target, 1)?;
        to_front(world, DOOR_SABER, node.group, again.clone())?;
        to_front(world, kind::CHANGE_FACING_OBJECT, node.group, again)?;
        world.call(Call::AddMoveToFront { object: me, mv: walk(node.group, point, object.area, target, 1, range) })?;
        return Ok(Outcome::Complete);
    }
    if world.flag(me, crate::interact::Flag::Faced)? == 0 {
        world.call(Call::SetFlag { id: me, flag: crate::interact::Flag::Faced, value: 1 })?;
        world.use_range(me, target)?;
        to_front(world, DOOR_SABER, node.group, again.clone())?;
        to_front(world, kind::CHANGE_FACING_OBJECT, node.group, again)?;
        return Ok(Outcome::Complete);
    }
    if world.object_field(me, field::SABER_STARTED)? == 0 {
        world.call(Call::Store { id: me, field: field::SABER_STARTED, value: 1 })?;
        world.call(Call::FacingHook(target))?;
        to_front(world, DOOR_SABER, node.group, again)?;
        let animation = vec![Param::Int(SABER_ANIMATION), Param::Float(1.0), Param::Float(SABER_SECONDS), Param::Int(1)];
        to_front(world, kind::PLAY_ANIMATION, node.group, animation)?;
        world.call(Call::StartTimingBar { id: me, ms: SABER_BAR_MS, kind: SABER_BAR_KIND })?;
        return Ok(Outcome::Complete);
    }
    let door = world.door_state(target)?.is_some();
    if door && trap_goes_off(world, me, target)? {
        post_script(world, me, target, ScriptEvent::new(script_event::TRAP_TRIGGERED))?;
        saber_reset(world, me, creature)?;
        return refuse(world, 0x5df623, "the door saber: a trapped door that dislikes the creature went off (OnTrapTriggered)");
    }
    if !world.in_use_range_flag(me, target, 0.0, 1)? {
        saber_reset(world, me, creature)?;
        return Ok(Outcome::Complete);
    }
    if door && let Some(lock) = world.lock(target)? {
        if lock.locked == 0 {
            world.call(Call::Feedback { id: me, message: FEEDBACK_NOT_LOCKED, object: None })?;
            saber_reset(world, me, creature)?;
            return refuse(world, 0x5df73f, "the door saber: the door is not locked");
        }
        if lock.key_required != 0 || world.is_plot(target)? {
            world.call(Call::Feedback { id: me, message: 0xf, object: None })?;
            world.call(Call::VoiceChat { id: me, chat: CHAT_NOT_OPENED })?;
            saber_reset(world, me, creature)?;
            return refuse(world, 0x5df740, "the door saber: the door requires a key or is plot-protected");
        }
    }
    if !door {
        return Err(Decline);
    }
    world.call(Call::SetLocked { target, door: true, locked: 0 })?;
    world.call(Call::OpenDoor { door: target, opener: me })?;
    world.call(Call::Event { caller: me, object: target, kind: event_kind::UNLOCK_OBJECT, script: None, absolute: false })?;
    post_script(world, me, target, ScriptEvent::new(script_event::UNLOCKED))?;
    if world.rand()? % 100 < 20 {
        world.call(Call::VoiceChat { id: me, chat: CHAT_OPENED })?;
    }
    saber_reset(world, me, creature)?;
    Ok(Outcome::Complete)
}
