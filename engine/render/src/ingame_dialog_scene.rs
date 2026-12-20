//! A placeable (the AnimList's participant a placeable of the area) goes to its client placeable through
//! `Placeables` (object_base.rs `PlaceableDriver::dialog_call`: CSWCPlaceable::SetAnimation and the fire-and-forget
//! queue), as SetDialogAnimations' placeable branch and the put-back of ResetDialogAnimations call it.
//! Not the game's: the anim base's virtual method flag (nothing reads it standalone) is not driven; a door (no
//! virtual method) or an object with neither a client creature nor a client placeable is not animated (a door's is
//! no client object here). CanPlayDialogAnimations reads the creature's `ServerView` (dead, party member, hit points
//! IsDebilitated is taken as false).

use crate::client_anim::FireForget;
use crate::ingame_dialog_anim::{DialogObjects, ServerObject, can_play_dialog_animations};
use crate::scene::Scene;

/// A scene with the way from a client object id to its instance and the party's characters.
pub struct SceneObjects<'a> {
    pub scene: &'a mut Scene,
    pub instance_of: &'a dyn Fn(u32) -> Option<usize>,
    pub party: [Option<u32>; 3],
    /// The area's client placeables, when the caller has them (None: no placeable is a placeable here).
    pub placeables: Option<Placeables<'a>>,
}

/// The client placeables a conversation's node animations reach: what keeps them (the viewer's `PlaceableDriver`, or
/// the render client's `Things` under `--client messages`), each one's scene instance, and the server placeable's
/// animation.
pub struct Placeables<'a> {
    pub driver: &'a mut dyn crate::object_base::DialogPlaceables,
    pub instance_of: &'a dyn Fn(u32) -> Option<usize>,
    pub server_animation: &'a dyn Fn(u32) -> Option<u16>,
}

impl SceneObjects<'_> {
    fn client(&self, id: u32) -> Option<&crate::client_anim::ClientCreature> {
        let i = (self.instance_of)(id)?;
        self.scene.instances.get(i)?.client.as_ref()
    }

    fn with<R>(&mut self, id: u32, f: impl FnOnce(&mut crate::client_anim::ClientCreature, &mut crate::scene::SceneBase, &crate::client_anim::AnimTable) -> R) -> Option<R> {
        let i = (self.instance_of)(id)?;
        self.scene.with_client(i, f)
    }

    /// The client placeable `id` (its scene instance), when it is one with a client.
    fn placeable(&self, id: u32) -> Option<usize> {
        let p = self.placeables.as_ref()?;
        let i = (p.instance_of)(id)?;
        p.driver.current(id).map(|_| i)
    }

    /// One call on the client placeable `id` (object_base.rs `dialog_call`); a creature's call is never one.
    fn placeable_call(&mut self, id: u32, call: crate::object_base::DialogCall) {
        if self.client(id).is_some() {
            return;
        }
        let Some(i) = self.placeable(id) else { return };
        let Some(p) = self.placeables.as_mut() else { return };
        let shown = p.driver.dialog_call(self.scene, id, i, call);
        println!("ui: dialogue animation on the placeable {id:#x} (instance {i}): {call:?}, it shows {shown:?}");
    }

    /// After SetDialogAnimations: why a participant does not show the animation its entry asked (None: it shows
    /// it, or has it queued). The reasons are SetDialogAnimations' own gates (finds no
    /// object, the object is not a creature, CanPlayDialogAnimations refuses) and SetAnimation's (the
    /// model has no such animation: the anim base's virtual method; a dead creature).
    pub fn not_shown(&mut self, id: u32, animation: u16) -> Option<String> {
        if self.client(id).is_none()
            && let Some(i) = self.placeable(id)
        {
            // A placeable's animation goes through its client's SetAnimation, which plays what its animations.2da rows
            // name (or nothing): the call's line says what it shows.
            let shown = self.placeables.as_ref().and_then(|p| p.driver.current(id));
            return (shown != Some(animation)).then(|| format!("the placeable (instance {i}) shows {shown:?}: CSWCPlaceable::SetAnimation maps {animation} through its anim base (placeable_client.rs server_to_client) and its model plays no row of it"));
        }
        let Some(i) = (self.instance_of)(id) else { return Some("no client object has that id".into()) };
        let Some(c) = self.client(id) else { return Some(format!("instance {i} is no client creature or client placeable (SetDialogAnimations animates no door)")) };
        if c.anim.current == animation || c.anim.queue.iter().any(|q| q.id == animation) {
            return None;
        }
        let server = c.anim.server;
        if !self.can_play(id) {
            return Some(format!("CanPlayDialogAnimations refuses it: {}", server.map_or("no server creature".to_string(), |s| format!("dead {}, party member {}, hit points {}", s.dead, s.party_member, s.hit_points))));
        }
        let has = self.with(id, |_, b, _| crate::client_anim::AnimBase::has(b, animation)).unwrap_or(false);
        if !has {
            return Some(format!("its model ({}) has no animation for {animation}", self.scene.instances[i].placed.template));
        }
        Some(format!("SetAnimation left {} showing", self.client(id).map_or(0, |c| c.anim.current)))
    }
}

impl DialogObjects for SceneObjects<'_> {
    fn resolves(&self, id: u32) -> bool {
        (self.instance_of)(id).is_some() || self.placeable(id).is_some()
    }
    fn is_client_object(&self, id: u32) -> bool {
        self.client(id).is_some() || self.placeable(id).is_some()
    }
    fn is_creature(&self, id: u32) -> bool {
        self.client(id).is_some()
    }
    /// virtual method: a client placeable (and no creature).
    fn is_placeable(&self, id: u32) -> bool {
        self.client(id).is_none() && self.placeable(id).is_some()
    }
    fn vf14(&self, _id: u32) -> bool {
        false
    }
    fn can_play(&self, id: u32) -> bool {
        let Some(c) = self.client(id) else { return false };
        let disabled = |a: u16| matches!(a, 0x2785 | 0x2786 | 0x2791 | 0x2792 | 0x279b | 0x2716 | 0x2718 | 0x27ac);
        if disabled(c.anim.current) || c.server.is_some_and(disabled) || disabled(c.anim.looping) {
            return false;
        }
        can_play_dialog_animations(id, |_| match c.anim.server {
            None => ServerObject::Missing,
            Some(s) => ServerObject::Creature { debilitated: s.debilitated, vf94: s.dead, f11ac: s.party_member, vf9c: s.hit_points },
        })
    }
    fn is_injured(&self, id: u32) -> bool {
        self.client(id).and_then(|c| c.anim.server).is_some_and(|s| s.injured)
    }
    fn current_animation(&self, id: u32) -> u16 {
        match self.client(id) {
            Some(c) => c.anim.current,
            None => self.placeables.as_ref().and_then(|p| p.driver.current(id)).unwrap_or(0),
        }
    }
    fn set_animation(&mut self, id: u32, animation: u16, keep: bool) {
        self.with(id, |c, base, t| {
            c.anim.speed = 1.0;
            c.anim.set_animation(animation, keep, base, t);
        });
        self.placeable_call(id, crate::object_base::DialogCall::Set(animation, keep));
    }
    fn add_fire_and_forget(&mut self, id: u32, animation: u16) {
        self.with(id, |c, base, t| {
            c.anim.speed = 1.0;
            c.anim.add_fire_forget(animation, FireForget::Plain, base, t);
        });
        self.placeable_call(id, crate::object_base::DialogCall::AddFireForget(animation));
    }
    fn abort_fire_and_forget(&mut self, id: u32) {
        self.with(id, |c, base, t| c.anim.abort_fire_forget(false, base, t));
        self.placeable_call(id, crate::object_base::DialogCall::Abort);
    }
    fn remove_all_fire_and_forget(&mut self, id: u32) {
        self.with(id, |c, _, _| c.anim.queue.clear());
        self.placeable_call(id, crate::object_base::DialogCall::RemoveAll);
    }
    fn animate_fire_and_forget(&mut self, id: u32) {
        self.with(id, |c, base, t| c.anim.animate_fire_and_forget(0, base, t));
    }
    fn look_at_nothing(&mut self, id: u32) {
        if let Some(i) = (self.instance_of)(id)
            && self.scene.head_turns.looking.contains_key(&i)
        {
            self.scene.look_at(i, None, 0.0);
        }
    }
    fn clear_field_54(&mut self, id: u32) {
        self.with(id, |c, _, _| c.anim.cutscene_lock = false);
        self.placeable_call(id, crate::object_base::DialogCall::ClearLock);
    }
    fn anim_base_flag(&mut self, _id: u32, _on: bool) {}
    fn placeable_animation(&self, id: u32) -> Option<u16> {
        self.placeables.as_ref().and_then(|p| (p.server_animation)(id))
    }
    fn party_character(&self, index: usize) -> Option<u32> {
        self.party.get(index).copied().flatten()
    }
}
