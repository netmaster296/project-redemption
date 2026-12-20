//! The scene side of the client placeable (placeable_client.rs): the placeable's anim base over
//! the scene's channels (`ObjectBase`, client_anim's `AnimBase` for an object that is not a
//! creature) and `PlaceableDriver`, which keeps one `PlaceableClient` per simulated placeable and
//! feeds it what the simulation shows of it.
//!
//! The anim base of a placeable (CSWCAnimBasePlaceable) maps the server number to an
//! animations.2da row (`placeable_client::server_to_client`), names it by the row's `name` and
//! plays it with the flags its SetAnimation picks from the number (`play_of`): the
//! flags the caller passes are not read.
//!
//! What drives it: tsl-sim sends the standalone no animation messages for placeables, so the
//! open state the simulation keeps (`Placeable::open`) stands for them: opening is the server
//! number 0x275b (OPEN) and closing 0x275c (CLOSE) set on the client placeable, whose
//! CSWCObject::SetAnimation then queues the transition animation (0x138 or 0x139) and its
//! sound. A placeable first seen open shows the open loop at once; one first seen closed keeps
//! the pose the scene gave it.

use std::collections::HashMap;
use std::rc::Rc;

use crate::client_anim::AnimBase;
use crate::object_anim::Table;
use crate::placeable_client::{self, Effect, PlaceableClient};
use crate::scene::Scene;
use tsl_formats::twoda::TwoDA;

/// A placeable's anim base over one scene instance.
pub struct ObjectBase<'a> {
    pub scene: &'a mut Scene,
    pub instance: usize,
    pub table: &'a Table,
}

impl ObjectBase<'_> {
    fn name(&self, id: u16) -> Option<String> {
        placeable_client::animation_name(self.table, id)
    }

    fn find(&self, id: u16) -> Option<&tsl_formats::mdl::Animation> {
        let name = self.name(id)?;
        crate::anim::find_animation(&self.scene.instances.get(self.instance)?.chain, &name)
    }
}

impl AnimBase for ObjectBase<'_> {
    fn has(&self, id: u16) -> bool {
        self.find(id).is_some()
    }

    fn length_ms(&self, id: u16) -> f32 {
        self.find(id).map_or(0.0, |a| if a.length > 0.0 { a.length * 1000.0 } else { 0.0 })
    }

    fn time_ms(&self, id: u16) -> f32 {
        let (Some(a), Some(inst)) = (self.find(id), self.scene.instances.get(self.instance)) else { return 0.0 };
        if !inst.animations.first().is_some_and(|n| n.eq_ignore_ascii_case(&a.name)) || a.length <= 0.0 {
            return 0.0;
        }
        let t = if inst.once { inst.clock.min(a.length) } else { inst.clock.rem_euclid(a.length) };
        if t <= 0.0 { 0.0 } else { t * 1000.0 }
    }

    fn play(&mut self, id: u16, speed: f32, _flags: u32, start: f32) {
        let play = placeable_client::play_of(id);
        if !play.named {
            return;
        }
        if let Some(name) = self.name(id) {
            self.scene.play_channel(self.instance, &name, if speed == 0.0 { 1.0 } else { speed }, play.flags, start);
        }
    }

    fn overlay(&mut self, _id: u16, _speed: f32, _flags: u32) {}

    fn out_of_place(&mut self, on: bool) {
        if let Some(inst) = self.scene.instances.get_mut(self.instance) {
            inst.out_of_place = on;
        }
    }
}

/// The server numbers a placeable's open state is shown with.
pub const OPEN: u16 = 0x275b;
pub const CLOSE: u16 = 0x275c;

/// What the simulation shows of a placeable: its open state, its animation id, its placeables.2da row and where it stands.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub open: u32,
    pub animation: u16,
    pub appearance: u32,
    pub position: [f32; 3],
}

/// One client placeable per simulated one.
#[derive(Default)]
pub struct PlaceableDriver {
    clients: HashMap<u32, (PlaceableClient, u16)>,
    table: Option<Table>,
    animations: Option<Rc<TwoDA>>,
    placeables: Option<TwoDA>,
    sounds: Option<TwoDA>,
}

impl PlaceableDriver {
    /// The tables, once: animations.2da from the scene, the other two from `read`.
    pub fn load(&mut self, scene: &Scene, read: impl Fn(&str) -> Option<TwoDA>) {
        if self.table.is_none()
            && let Some(a) = scene.animations.as_ref()
        {
            self.table = Some(Table::new(a));
            self.animations = Some(a.clone());
            self.placeables = read("placeables");
            self.sounds = read("placeableobjsnds");
        }
    }

    /// Forget the placeables (a new area).
    pub fn clear(&mut self) {
        self.clients.clear();
    }

    /// The client placeable's (the animation it shows), None before its first frame made it.
    pub fn current(&self, id: u32) -> Option<u16> {
        self.clients.get(&id).map(|c| c.0.anim.current)
    }

    pub fn dialog_call(&mut self, scene: &mut Scene, id: u32, instance: usize, call: DialogCall) -> Option<u16> {
        let table = self.table.as_ref()?;
        let (client, _) = self.clients.get_mut(&id)?;
        let mut base = ObjectBase { scene, instance, table };
        Some(call.apply(client, &mut base, table))
    }
}

/// The client placeables the conversation's node animations reach (ingame_dialog_scene.rs `Placeables`): the viewer's own
/// per-placeable clients (PlaceableDriver, --client match) or the render client's (client_doors.rs Things, --client
/// messages, where the 'A' and 'U' records make and run them). The calls are the same on both: the game's
/// SetDialogAnimations reaches the one client placeable the area has.
pub trait DialogPlaceables {
    /// The client placeable's (the animation it shows), None when there is no client placeable `id`.
    fn current(&self, id: u32) -> Option<u16>;

    /// One conversation call on the client placeable `id` shown by scene instance `instance`; what it shows after, None
    /// when there is no client placeable `id`.
    fn dialog_call(&mut self, scene: &mut Scene, id: u32, instance: usize, call: DialogCall) -> Option<u16>;
}

impl DialogPlaceables for PlaceableDriver {
    fn current(&self, id: u32) -> Option<u16> {
        PlaceableDriver::current(self, id)
    }

    fn dialog_call(&mut self, scene: &mut Scene, id: u32, instance: usize, call: DialogCall) -> Option<u16> {
        PlaceableDriver::dialog_call(self, scene, id, instance, call)
    }
}

impl DialogCall {
    /// The call made on a client placeable (CSWCPlaceable::SetAnimation, AddFireAndForgetAnimation
    /// AbortFireForgetAnimation, RemoveAllFireForgetAnimations, the cleared); what it shows after.
    pub fn apply(self, client: &mut PlaceableClient, base: &mut ObjectBase, table: &Table) -> u16 {
        match self {
            DialogCall::Set(animation, keep) => {
                client.set_animation(animation, keep, base, table);
            }
            DialogCall::AddFireForget(animation) => client.add_fire_forget(animation, base),
            DialogCall::Abort => client.anim.abort_fire_forget(false, base, table),
            DialogCall::RemoveAll => client.anim.queue.clear(),
            DialogCall::ClearLock => client.anim.cutscene_lock = false,
        }
        client.anim.current
    }
}

/// The conversation's calls on a client placeable (`PlaceableDriver::dialog_call`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogCall {
    /// virtual method(animation, 0, keep): SetAnimation.
    Set(u16, bool),
    /// virtual method(animation, 0).
    AddFireForget(u16),
    /// AbortFireForgetAnimation(0).
    Abort,
    /// RemoveAllFireForgetAnimations.
    RemoveAll,
    /// The object's set to 0.
    ClearLock,
}

impl PlaceableDriver {

    /// One frame for the placeable `id` shown by scene instance `instance`: its simulated open
    /// state and appearance, the position it stands at, and the milliseconds since the last
    /// frame. Returns the effects (sounds) to play.
    pub fn frame(&mut self, scene: &mut Scene, id: u32, instance: usize, seen: Seen, dt_ms: u32) -> Vec<Effect> {
        let Seen { open, animation, appearance, position } = seen;
        let Some(table) = self.table.as_ref() else { return Vec::new() };
        let sound_app = self.placeables.as_ref().and_then(|p| p.get(appearance as usize, "SoundAppType")).and_then(|v| v.trim().parse::<i32>().ok());
        let want = if animation != 0 { animation } else if open != 0 { OPEN } else { CLOSE };
        let first = !self.clients.contains_key(&id);
        let (client, shown) = self.clients.entry(id).or_insert_with(|| (PlaceableClient::new(position), want));
        client.sound_app_type = sound_app;
        client.appearance = appearance as i32;
        let mut base = ObjectBase { scene, instance, table };
        if first {
            // Seen for the first time: the state it has is the state it shows, with no transition.
            // A closed one keeps what the scene gave it (its default pose): the constructor's 0x275c.
            client.anim.looping = want;
            client.anim.current = want;
            if want != CLOSE {
                base.play(want, 1.0, 0, 0.0);
            }
        } else if *shown != want {
            *shown = want;
            client.set_animation(want, false, &mut base, table);
        }
        client.anim.now += u64::from(dt_ms);
        client.ai_update_clock(dt_ms);
        client.animation_update(&mut base, table, self.sounds.as_ref())
    }
}
