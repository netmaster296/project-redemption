//! CSWSObject::AIActionUseObject: an object using a placeable (or
//! opening and closing a container item).

use tsl_walkmesh::Vec3;

use crate::interact::{
    Call, Checked, Decline, GROUP_CURRENT, MoveToPoint, Node, Outcome, Param, Placeable, ScriptEvent, dying, kind, object_kind, post_script, refuse,
    script_event, to_front,
};
use crate::lock::LockWorld;

/// The opening animation (a placeable's, or the user's without a player).
pub const OPEN_ANIMATION: u32 = 0x275b;
/// The client placeable's animation whose length the opening waits.
pub const OPEN_ANIMATION_CLIENT: u32 = 0x138;
/// The wait without a client placeable, and behind the walk.
const HALF_SECOND: f32 = 0.5;

/// A placeable that doesn't like the creature goes off below this reputation.
const FRIENDLY: i32 = 90;

/// The feedback for a placeable still locked.
const FEEDBACK_LOCKED: u32 = 0xd;

/// What AIActionUseObject reads beyond the lock handlers' world.
pub trait UseWorld: LockWorld {
    /// CClientExoApp::GetInGameGui's (a panel is up).
    fn gui_panel(&mut self) -> Checked<u32>;
    /// CSWSObject::GetArea is there for `id`.
    fn in_area(&mut self, id: u32) -> Checked<bool>;
    /// A placeable's fields (None: not a placeable).
    fn placeable(&mut self, id: u32) -> Checked<Option<Placeable>>;
    /// placeables.2da's SoundAppType for the appearance, and placeablesounds.2da's "Opened" for
    /// it ("" when either is missing).
    fn opened_sound(&mut self, appearance: u32) -> Checked<Vec<u8>>;
    /// CSWSPlaceable::GetClientPlaceable's CSWCObject::GetAnimationLength(0x138) (st0, as a
    /// double), None without a client placeable.
    fn animation_length(&mut self, placeable: u32) -> Checked<Option<f64>>;
    /// CExoSound::Play3DOneShotSound(sound, position, 0.0, 0x16, 0, 0, 0.0, 0.0): the sound plays,
    /// its length in ms.
    fn play_sound(&mut self, sound: &[u8], position: Vec3) -> Checked<u32>;
    fn item_container(&mut self, item: u32) -> Checked<bool>;
    /// GetClientObjectByObjectId(id): None without one, else the first word of its block
    /// (the container the player has open).
    fn client_open_item(&mut self, id: u32) -> Checked<Option<u32>>;
}

/// CSWSObject::AIActionUseObject: the node's target (object 0).
pub fn ai_action_use_object<W: UseWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    let creature = world.creature(me)?;
    let down = creature.is_some() && dying(world, me)?;
    if world.dead(me)? || down {
        return refuse(world, 0x5dfcaa, "the user is dead (GetDead) or a party member below 1 hit point (GetCurrentHitPoints(0))");
    }
    if creature.is_some_and(|c| c.party) && world.gui_panel()? != 0 {
        return refuse(world, 0x5dfd39, "a party member's use while a GUI panel is up");
    }
    let target_id = node.object(0);
    let Some(target) = world.object(target_id)? else { return refuse(world, 0x5dfda4, "the target is not a game object (GetGameObject)") };
    let target_down = target.creature && dying(world, target_id)?;
    if world.dead(target_id)? || target_down {
        return refuse(world, 0x5dfe38, "the target is dead (GetDead) or dying (GetCurrentHitPoints(0) below 1)");
    }
    if world.in_area(target_id)? && creature.is_some() {
        world.call(Call::ResetActivity { id: me, n: 2 })?;
        world.call(Call::SetActivity { id: me, flags: 4, on: 0, extra: 0 })?;
        if !world.in_use_range(me, target_id, 0.0)? {
            let (point, range) = world.use_range(me, target_id)?;
            let area = world.object(me)?.ok_or(Decline)?.area;
            to_front(world, kind::USE_OBJECT, node.group, vec![Param::Object(target_id)])?;
            to_front(world, kind::WAIT, GROUP_CURRENT, vec![Param::Float(HALF_SECOND)])?;
            to_front(world, kind::CHANGE_FACING_OBJECT, GROUP_CURRENT, vec![Param::Object(target_id)])?;
            to_front(
                world,
                kind::CHECK_MOVE_TO_OBJECT_RADIUS,
                node.group,
                vec![Param::Object(target_id), Param::Int(1), Param::Float(range), Param::Float(range), Param::Int(1)],
            )?;
            let mv = MoveToPoint { bit_9: 1, ..MoveToPoint::run_to(node.group, point, area, target_id, range) };
            world.call(Call::AddMoveToFront { object: me, mv })?;
            return Ok(Outcome::Complete);
        }
    }
    world.call(Call::FacingHook(target_id))?;
    if target.kind != object_kind::PLACEABLE {
        if target.kind == object_kind::ITEM && world.item_container(target_id)? {
            match world.client_open_item(me)? {
                None => {}
                Some(open) if open != target_id => world.call(Call::OpenItemInventory { item: target_id, opener: me })?,
                Some(_) => world.call(Call::CloseItemInventory { item: target_id, opener: me })?,
            }
        }
        return Ok(Outcome::Complete);
    }
    let p = world.placeable(target_id)?.ok_or(Decline)?;
    if p.useable == 0 {
        return refuse(world, 0x5e0123, "the placeable is not Useable");
    }
    if p.trap != 0
        && let Some(c) = creature
        && world.reputation(target_id, me)? < FRIENDLY
        && p.faction != c.faction
    {
        post_script(world, me, target_id, ScriptEvent::new(script_event::TRAP_TRIGGERED))?;
        return refuse(world, 0x5e0296, "a trapped placeable that dislikes the creature went off (OnTrapTriggered)");
    }
    if p.has_inventory != 0 {
        let locked = world.lock(target_id)?.is_some_and(|l| l.locked != 0);
        if locked && creature.is_some() && !world.try_key(me, target_id, 0)? {
            world.call(Call::Feedback { id: me, message: FEEDBACK_LOCKED, object: Some(target_id) })?;
        } else if let Some(outcome) = open(world, node, me, target_id, target.position, &p, locked)? {
            return Ok(outcome);
        }
    }
    post_script(world, me, target_id, ScriptEvent::new(script_event::USED))?;
    Ok(Outcome::Complete)
}

fn open<W: UseWorld + ?Sized>(world: &mut W, node: &Node, me: u32, id: u32, at: Vec3, p: &Placeable, locked: bool) -> Checked<Option<Outcome>> {
    let sound = world.opened_sound(p.appearance)?;
    if !world.has_client_object(me)? {
        world.noted(
            if locked { 0x5e0506 } else { 0x5e0956 },
            "AIActionUseObject: the user is not the creature a player controls (GetClientObjectByObjectId NULL): the container's opened animation and sound, no window, then OnUsed",
        );
        if p.opening != 0 {
            world.call(Call::SetOpening { placeable: id, opening: 0 })?;
        }
        world.call(Call::SetAnimation { id: me, animation: OPEN_ANIMATION })?;
        world.play_sound(&sound, at)?;
        return Ok(None);
    }
    if p.inventory_open != 0 {
        world.noted(if locked { 0x5e050f } else { 0x5e095f }, "AIActionUseObject: the container's window is up already: done, nothing opened and no OnUsed");
        return Ok(Some(Outcome::Complete));
    }
    if p.opening == 0 {
        to_front(world, kind::USE_OBJECT, node.group, vec![Param::Object(id)])?;
        let wait = match world.animation_length(id)? {
            None => HALF_SECOND,
            Some(length) => {
                let animation = (length / 1000.0) as f32;
                let ms = world.play_sound(&sound, at)?;
                let heard = (ms as f64 / 1000.0) as f32;
                // `anim < sound` (ordered) and `anim != 0.0`: the sound's length.
                if animation < heard && animation != 0.0 { heard } else { animation }
            }
        };
        to_front(world, kind::WAIT, node.group, vec![Param::Float(wait)])?;
        world.call(Call::SetAnimation { id, animation: OPEN_ANIMATION })?;
        world.call(Call::SetOpening { placeable: id, opening: 1 })?;
        return Ok(Some(Outcome::Complete));
    }
    world.call(Call::OpenPlaceableInventory { placeable: id, opener: me })?;
    world.call(Call::SetOpening { placeable: id, opening: 0 })?;
    world.call(Call::SetPlaceableSpeed { placeable: id, speed: 1.0 })?;
    Ok(None)
}
