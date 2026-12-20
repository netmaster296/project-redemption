//! `SetPosition` is what shows a door or placeable: its 'A' record carries no position, so the object is made at the
//! origin and `SetArea`'s `SetObjectVisibilityOnSetArea` hides it; the 'U' that follows it in the same
//! visit (mask 0xfffffff7) sets the position, and SetPosition, for a placeable, door or item with an area, fades it in
//! (`SetFadeState(1)`, `SetDesiredFadeState(1, 0, 0, 0)`; not for a placeable whose server placeable is a body bag not
//! yet visible: set and clear).
//!
//! Wave 3 (rc-client-objects-update) adds the rest of the common part and what the game's client does with a door, a
//! placeable and a trigger once it has them, in the game's order:

use std::collections::HashMap;
use std::rc::Rc;

use glam::Vec3;
use tsl_formats::twoda::TwoDA;
use tsl_net::client::door_apply::{self, LockUpdate};
use tsl_net::client::trigger_apply;
use tsl_net::client::world::{Applied, Deletion};
use tsl_net::ids::ClientId;
use tsl_net::toserver::Decline;
use tsl_net::update::{CreateBody, Lockable, UpdateObject};

use crate::area::{ObjectKind, Placed};
use crate::client_anim::AnimBase;
use crate::client_object::{ClientObject, ObjectHost, TYPE_DOOR, TYPE_ITEM, TYPE_PLACEABLE};
use crate::door_client::{self, DoorClient};
use crate::object_anim::Table;
use crate::object_base::{DialogCall, DialogPlaceables, ObjectBase};
use crate::placeable_client::{self, PlaceableClient};
use crate::render_client::{ClientIo, ID_MASK, Kind, ObjIo, RenderClient};
use crate::scene::Scene;
use crate::sound_calls::{self, Call};
use crate::trigger_client::TriggerClient;

/// The 'U' common part's mask bits the render client applies: position, orientation, the portrait, the speed and
/// animation, and the type's 0x10 block. The 0x8 bit (the visual effects) is counted, not applied.
pub const APPLIED_BITS: u32 = 0x1 | 0x2 | 0x4 | 0x10 | 0x20;

pub const PORTRAIT: u32 = 0x1_0020;
pub const SPEED: u32 = 0x4c;
pub const CURSOR: u32 = 0x1_0030;
pub const APPEARANCE: u32 = 0x10c;
/// The animation number the last 'A' or 'U' asked `SetAnimation` for (the checks read it).
pub const ASKED: u32 = 0x1_0040;

pub fn set_position(block: &mut ClientObject, h: &mut impl ObjectHost, position: [f32; 3], server_placeable: Option<(u32, u32)>) {
    block.position = position;
    if matches!(block.kind, TYPE_PLACEABLE | TYPE_DOOR | TYPE_ITEM) {
        let mut show = true;
        if block.kind == TYPE_PLACEABLE && server_placeable.is_some_and(|(f498, f49c)| f498 != 0 && f49c == 0) {
            show = false;
        }
        if show && block.area != 0 {
            block.set_fade_state(h, 1);
            block.set_desired_fade_state(h, 1, 0, 0, 0);
        }
    }
}

pub fn set_orientation(block: &mut ClientObject, orientation: [f32; 3]) {
    block.orientation = tsl_net::client::creature_apply::normalize(orientation);
}

/// The scene's facing (radians about +Z; the models face +Y) of an object whose orientation is the vector `o`, as
/// `area::creature_placed` turns a creature: +Y turned onto the orientation. For a door or placeable this is the GIT's
/// Bearing, which the area's load uses as the facing (the server's orientation is the bearing's +Y turned:
/// (-sin b, cos b, 0); checked on 101PER's doors in tests/render_client.rs).
pub fn facing(o: [f32; 3]) -> f32 {
    if o[0] == 0.0 && o[1] == 0.0 { 0.0 } else { o[1].atan2(o[0]) - std::f32::consts::FRAC_PI_2 }
}

/// The open state is given (0 closed, 1 and 2 open one way or the other, 3 the door's VisibleModel 0)
/// as the animation the area's load holds an open door in (`Area::add_door`).
pub fn open_animation(state: u32) -> Option<String> {
    match state {
        1 => Some("opened1".to_string()),
        2 => Some("opened2".to_string()),
        _ => None,
    }
}

/// The tint's three floats from the handlers' `Tint` step.
pub fn tint(bits: [u32; 3]) -> [f32; 3] {
    bits.map(f32::from_bits)
}

/// A door's or placeable's scene object as the area's load places one (`Area::add_door`, `Area::add_placeable`), from
/// what the 'A' handler did: its model (the `LoadModel` step's resref), its tint (the `Tint` step), the open state of a
/// door. The position and facing are the block's (the origin until the first 'U').
pub fn placed(kind: ObjectKind, id: u32, model: &str, block: &ClientObject, tint_bits: Option<[u32; 3]>, open_state: Option<u32>, template: &str) -> Placed {
    Placed {
        kind,
        object: Some(tsl_world::ObjectId(id)),
        model: model.to_string(),
        position: block.position,
        facing: facing(block.orientation),
        head: None,
        head_texture: None,
        texture: None,
        tweak_colour: tint_bits.map(tint),
        animation: if kind == ObjectKind::Door { open_state.and_then(open_animation) } else { None },
        template: template.to_string(),
        weapons: Vec::new(),
        client: None,
    }
}

/// The scene's transform for the block's position and orientation.
pub fn transform(block: &ClientObject) -> (Vec3, f32) {
    (Vec3::from(block.position), facing(block.orientation))
}

// --- the door's and the placeable's animation (wave 3) ---------------------------------------------------------------

/// `CSWCAnimBaseDoor` over one scene instance (door_client.rs's mapping of a server number to an animations.2da row
/// and the flags SetAnimationInternal plays it with): the `AnimBase` the door's state machine plays through.
pub struct DoorBase<'a> {
    pub scene: &'a mut Scene,
    pub instance: usize,
    pub table: &'a Table,
}

impl DoorBase<'_> {
    fn fallback_name(name: &str) -> Option<&'static str> {
        if name.eq_ignore_ascii_case("opening2") {
            Some("opening1")
        } else if name.eq_ignore_ascii_case("opened2") {
            Some("opened1")
        } else if name.eq_ignore_ascii_case("closing2") {
            Some("closing1")
        } else {
            None
        }
    }

    fn name(&self, id: u16) -> Option<String> {
        let name = self.table.name(door_client::server_to_client(id));
        if name.is_empty() {
            return None;
        }
        if let Some(inst) = self.scene.instances.get(self.instance)
            && crate::anim::find_animation(&inst.chain, name).is_none()
            && let Some(fb) = Self::fallback_name(name)
            && crate::anim::find_animation(&inst.chain, fb).is_some()
        {
            return Some(fb.to_string());
        }
        Some(name.to_string())
    }

    fn find(&self, id: u16) -> Option<&tsl_formats::mdl::Animation> {
        let name = self.name(id)?;
        crate::anim::find_animation(&self.scene.instances.get(self.instance)?.chain, &name)
    }
}

impl AnimBase for DoorBase<'_> {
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
        let play = door_client::play_of(id);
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

/// The anim base of an object whose model did not load: it has no animation, plays none, and
/// the object's own state is still set.
struct NoModel;

impl AnimBase for NoModel {
    fn has(&self, _id: u16) -> bool {
        false
    }

    fn length_ms(&self, _id: u16) -> f32 {
        0.0
    }

    fn time_ms(&self, _id: u16) -> f32 {
        0.0
    }

    fn play(&mut self, _id: u16, _speed: f32, _flags: u32, _start: f32) {}

    fn overlay(&mut self, _id: u16, _speed: f32, _flags: u32) {}
}

/// One client door's or placeable's animation state.
#[derive(Clone, Debug)]
enum Thing {
    Door(DoorClient),
    Placeable(PlaceableClient),
}

/// The conversation's node animations on the render client's placeables (ingame_dialog_scene.rs `Placeables`): the same
/// calls as the viewer's own driver takes (object_base.rs `DialogCall::apply`), on the placeable the 'A' record made.
impl DialogPlaceables for Things {
    fn current(&self, id: u32) -> Option<u16> {
        match self.states.get(&id)? {
            Thing::Placeable(p) => Some(p.anim.current),
            Thing::Door(_) => None,
        }
    }

    fn dialog_call(&mut self, scene: &mut Scene, id: u32, instance: usize, call: DialogCall) -> Option<u16> {
        let Things { animations, states, .. } = self;
        let Some(Thing::Placeable(p)) = states.get_mut(&id) else { return None };
        let mut base = ObjectBase { scene, instance, table: animations };
        Some(call.apply(p, &mut base, animations))
    }
}

/// What the animations did, for the tallies.
#[derive(Clone, Debug, Default)]
pub struct ThingsTally {
    /// `SetAnimation` calls the 'A' and 'U' records made, and those the model had no animation for.
    pub animations: u64,
    pub no_animation: u64,
    /// The one-shot sounds a transition played (door_client.rs, placeable_client.rs) and the Gob hit flags a door's open
    /// state set.
    pub sounds: u64,
    pub hit_flags: u64,
    /// 'U' bits applied that have no scene effect: the portrait (0x20) and the 0x10 blocks.
    pub portraits: u64,
    pub locks: u64,
    /// 'U' bit 0x8 (the visual effects) met, and 'U' bit 0x4 of an object that has no animation state (item, trigger).
    pub effects_bits: u64,
    pub animation_unowned: u64,
}

/// The doors' and placeables' animation state, keyed by the server id, and the tables it reads. Made by the 'A'
/// handlers' results ([`RenderClient::thing_made`]), run by the objects' AIUpdate ([`RenderClient::things_ai_update`]).
#[derive(Clone, Debug, Default)]
pub struct Things {
    animations: Table,
    doortypes: Option<Rc<TwoDA>>,
    genericdoors: Option<Rc<TwoDA>>,
    placeables: Option<Rc<TwoDA>>,
    sounds: Option<Rc<TwoDA>>,
    states: HashMap<u32, Thing>,
    /// The client triggers (trigger_client.rs `TriggerClient`) by the server id: the outline the 'A' record carried and the
    /// flags the handler stored, kept for the mines and traps (sa-mines-traps-scene); the scene draws none of it.
    pub triggers: HashMap<u32, TriggerClient>,
    pub tally: ThingsTally,
}

impl Things {
    /// The 2DAs the objects read: animations.2da (the scene's), and doortypes, genericdoors, placeables and
    /// placeableobjsnds.
    pub fn set_tables(&mut self, animations: Option<&TwoDA>, doortypes: Option<Rc<TwoDA>>, genericdoors: Option<Rc<TwoDA>>, placeables: Option<Rc<TwoDA>>, sounds: Option<Rc<TwoDA>>) {
        self.animations = animations.map(Table::new).unwrap_or_default();
        self.doortypes = doortypes;
        self.genericdoors = genericdoors;
        self.placeables = placeables;
        self.sounds = sounds;
    }

    /// A 3/8: the object array is renewed, every state goes (the tables stay).
    pub fn clear(&mut self) {
        self.states.clear();
        self.triggers.clear();
    }

    pub fn forget(&mut self, id: u32) {
        self.states.remove(&id);
        self.triggers.remove(&id);
    }

    pub fn made_trigger(&mut self, id: u32, vertices: &[[u32; 3]], trapped: bool, transition: bool, hostile: bool, highlight: u32) {
        let corners = vertices.iter().map(|v| v.map(f32::from_bits)).collect();
        let mut t = TriggerClient::new(corners);
        t.no_highlight = trapped;
        t.transition = transition;
        t.flag_114 = hostile;
        t.highlight_value = f32::from_bits(highlight);
        t.update_position();
        self.triggers.insert(id, t);
    }

    pub fn has(&self, id: u32) -> bool {
        self.states.contains_key(&id)
    }

    pub fn made_door(&mut self, id: u32, position: [f32; 3], door_type: u8, generic_type: u8) {
        let mut d = DoorClient::new(position);
        d.door_type = door_type;
        d.generic_type = generic_type;
        self.states.insert(id, Thing::Door(d));
    }

    /// `CSWCPlaceable::CSWCPlaceable` and its `SetAppearance` row.
    pub fn made_placeable(&mut self, id: u32, position: [f32; 3], appearance: i32) {
        let mut p = PlaceableClient::new(position);
        p.appearance = appearance;
        self.states.insert(id, Thing::Placeable(p));
    }

    /// The door's open state: stored, the Gob's flag counted.
    pub fn door_state(&mut self, id: u32, state: u8) {
        if let Some(Thing::Door(d)) = self.states.get_mut(&id)
            && d.set_state(state).is_some()
        {
            self.tally.hit_flags += 1;
        }
    }

    /// The animation an 'A' record carries: a door's ( set, a looping one becomes the looping
    /// animation, the anim base plays it at once) or a placeable's dispatch table `SetAnimation(animation, 0, 0)` (taken
    /// only while the server placeable holds no animation lock: `locked`).
    pub fn arrived(&mut self, id: u32, animation: u16, locked: bool, scene: &mut Scene, instance: Option<usize>) {
        let Things { animations, states, tally, .. } = self;
        tally.animations += 1;
        match states.get_mut(&id) {
            Some(Thing::Door(d)) => {
                d.anim.current = animation;
                d.anim.set_looping(animation, animations);
                match instance {
                    Some(instance) => DoorBase { scene, instance, table: animations }.play(animation, 1.0, 0, 0.0),
                    None => NoModel.play(animation, 1.0, 0, 0.0),
                }
            }
            Some(Thing::Placeable(p)) => {
                p.server_locked = locked;
                let played = match instance {
                    Some(instance) => p.set_animation(animation, false, &mut ObjectBase { scene, instance, table: animations }, animations),
                    None => p.set_animation(animation, false, &mut NoModel, animations),
                };
                if !played {
                    tally.no_animation += 1;
                }
            }
            None => {}
        }
    }

    /// The 'U' common part's 0x4: the speed stored, a door's open state from the animation
    /// (0x2726, 0x2742, 0x2743 give 0, 1, 2), then dispatch table `SetAnimation(animation, 0, 0)`. `None` for an object
    /// with no animation state here; for a door `Some(Some(state))` when the animation gave one.
    pub fn animate(&mut self, id: u32, animation: u16, speed: u32, locked: bool, scene: &mut Scene, instance: Option<usize>) -> Option<Option<u8>> {
        let Things { animations, states, tally, .. } = self;
        tally.animations += 1;
        match states.get_mut(&id)? {
            Thing::Door(d) => {
                d.anim.speed = f32::from_bits(speed);
                let state = match animation {
                    0x2726 => Some(0),
                    0x2742 => Some(1),
                    0x2743 => Some(2),
                    _ => None,
                };
                if let Some(s) = state
                    && d.set_state(s).is_some()
                {
                    tally.hit_flags += 1;
                }
                let played = match instance {
                    Some(instance) => d.anim.set_animation(animation, false, &mut DoorBase { scene, instance, table: animations }, animations),
                    None => d.anim.set_animation(animation, false, &mut NoModel, animations),
                };
                if !played {
                    tally.no_animation += 1;
                }
                Some(state)
            }
            Thing::Placeable(p) => {
                p.anim.speed = f32::from_bits(speed);
                p.server_locked = locked;
                let played = match instance {
                    Some(instance) => p.set_animation(animation, false, &mut ObjectBase { scene, instance, table: animations }, animations),
                    None => p.set_animation(animation, false, &mut NoModel, animations),
                };
                if !played {
                    tally.no_animation += 1;
                }
                Some(None)
            }
        }
    }

    /// The object's AIUpdate: the milliseconds since the last one, the
    /// fade countdown, then AnimationUpdate (the queued transition plays, its sound is asked for). The sounds go to
    /// the viewer's queue as door and placeable sounds do (`sound_calls`).
    pub fn ai_update(&mut self, id: u32, dt_ms: u32, position: [f32; 3], scene: &mut Scene, instance: usize) {
        let Things { animations, doortypes, genericdoors, placeables, sounds, states, tally, .. } = self;
        match states.get_mut(&id) {
            Some(Thing::Door(d)) => {
                d.position = position;
                d.anim.now += u64::from(dt_ms);
                d.ai_update_clock(dt_ms);
                let sound_app = match (doortypes.as_deref(), genericdoors.as_deref()) {
                    (Some(types), Some(generic)) => d.sound_app_type(types, generic),
                    _ => None,
                };
                let mut base = DoorBase { scene, instance, table: animations };
                for e in d.animation_update(&mut base, animations, sound_app, sounds.as_deref()) {
                    match e {
                        door_client::Effect::OneShot { resref, position, height, group } => {
                            tally.sounds += 1;
                            sound_calls::push(Call::Bolt { sound: resref, at: [position[0], position[1], position[2] + height], group: group as u8 });
                        }
                        // runs at every AnimationUpdate that shows a state's loop: not counted per frame.
                        door_client::Effect::GobHitFlag(_) => {}
                    }
                }
            }
            Some(Thing::Placeable(p)) => {
                p.position = position;
                // SetAppearance's row (-1 until it ran): placeables.2da's SoundAppType of it.
                p.sound_app_type = usize::try_from(p.appearance)
                    .ok()
                    .and_then(|row| placeables.as_deref()?.get(row, "SoundAppType"))
                    .and_then(|v| v.trim().parse::<i32>().ok());
                p.anim.now += u64::from(dt_ms);
                p.ai_update_clock(dt_ms);
                let mut base = ObjectBase { scene, instance, table: animations };
                for e in p.animation_update(&mut base, animations, sounds.as_deref()) {
                    let placeable_client::Effect::OneShot { resref, position, height, group } = e;
                    tally.sounds += 1;
                    sound_calls::push(Call::Bolt { sound: resref, at: [position[0], position[1], position[2] + height], group: group as u8 });
                }
            }
            None => {}
        }
    }

    /// The tally line (`ui: client: ...`, with the render client's).
    pub fn lines(&self) -> Vec<String> {
        let t = &self.tally;
        if t.animations + t.sounds + t.portraits + t.locks + t.effects_bits + t.animation_unowned == 0 {
            return Vec::new();
        }
        vec![format!(
            "ui: client: doors and placeables: {} animations set ({} the model has none of), {} transition sounds, {} hit flags, {} portraits, {} lock blocks; 'U' bit 8 met {}, bit 4 of an object with no animation {}; {} animated now",
            t.animations,
            t.no_animation,
            t.sounds,
            t.hit_flags,
            t.portraits,
            t.locks,
            t.effects_bits,
            t.animation_unowned,
            self.states.len()
        )]
    }
}

impl RenderClient {
    /// A door or placeable the 'A' handler made (the scene gave it `instance`, or none when its model did not load: the
    /// object's own state, the door's open state byte, is kept all the same): the object's own animation state
    /// its open state, and the animation the
    /// record carried.
    pub(crate) fn thing_made(&mut self, kind: Kind, key: u32, instance: Option<usize>, io: &mut ClientIo) {
        let Some(o) = self.objects.get_mut(&key) else { return };
        let position = o.block.position;
        match kind {
            Kind::Door => {
                let door_type = o.fields.get(&0x128).copied().unwrap_or(0xff) as u8;
                let generic = o.fields.get(&0x129).copied().unwrap_or(0xff) as u8;
                let state = o.open_state;
                self.things.made_door(key, position, door_type, generic);
                if let Some(s) = state {
                    self.things.door_state(key, s as u8);
                }
            }
            Kind::Placeable => {
                let appearance = o.fields.get(&APPEARANCE).copied().unwrap_or(u32::MAX) as i32;
                self.things.made_placeable(key, position, appearance);
            }
            _ => return,
        }
        self.thing_arrived(key, instance, io);
    }

    /// The animation the handler's last 'A' step carried (`ClientObject::animated`), set on the object's state.
    pub(crate) fn thing_arrived(&mut self, key: u32, instance: Option<usize>, io: &mut ClientIo) {
        let Some(o) = self.objects.get_mut(&key) else { return };
        let Some(animation) = o.animated.take() else { return };
        o.fields.insert(ASKED, u32::from(animation));
        let locked = o.kind == Kind::Placeable && io.peek.server_placeable(key).is_some_and(|s| s.has_creature != 0 && s.creature != 0);
        self.things.arrived(key, animation, locked, io.scene, instance);
    }

    /// The doors' and placeables' AIUpdate for the object `id`, before its FadeObject ( and run
    /// AnimationUpdate, then FadeObject).
    pub(crate) fn things_ai_update(&mut self, id: u32, frame_ms: u32, io: &mut ClientIo) {
        if !self.things.has(id) {
            return;
        }
        let Some(o) = self.objects.get(&id) else { return };
        let Some(instance) = o.instance else { return };
        self.things.ai_update(id, frame_ms, o.block.position, io.scene, instance);
    }

    pub(crate) fn common_rest(&mut self, u: &UpdateObject, io: &mut ClientIo) {
        let key = u.id.raw() & ID_MASK;
        let Some(o) = self.objects.get_mut(&key) else { return };
        let kind = o.kind;
        let mut parts: Vec<String> = Vec::new();
        if u.mask & 1 != 0 {
            let p = o.block.position;
            parts.push(format!("position {:.2},{:.2},{:.2}", p[0], p[1], p[2]));
        }
        if u.mask & 2 != 0 {
            let p = o.block.orientation;
            parts.push(format!("orientation {:.2},{:.2},{:.2}", p[0], p[1], p[2]));
        }
        if u.mask & 0x20 != 0 {
            parts.push(format!("portrait {:#x}", u.portrait));
            o.fields.insert(PORTRAIT, u32::from(u.portrait));
            if u.portrait >= 0xfffe {
                let end = u.portrait_resref.iter().position(|&b| b == 0).unwrap_or(16);
                o.texts.insert(PORTRAIT, u.portrait_resref[..end].to_ascii_lowercase());
            }
            self.things.tally.portraits += 1;
        }
        // 0x4: the speed, a door's open state, SetAnimation.
        if u.mask & 4 != 0 {
            let instance = o.instance;
            o.fields.insert(SPEED, u.anim_speed);
            o.fields.insert(ASKED, u32::from(u.animation));
            let locked = kind == Kind::Placeable && io.peek.server_placeable(key).is_some_and(|s| s.has_creature != 0 && s.creature != 0);
            let state = self.things.animate(key, u.animation, u.anim_speed, locked, io.scene, instance);
            match state {
                Some(Some(s)) => {
                    parts.push(format!("animation {:#x} (speed {}, the door's open state {s})", u.animation, f32::from_bits(u.anim_speed)));
                    if let Some(o) = self.objects.get_mut(&key) {
                        o.open_state = Some(u32::from(s));
                    }
                }
                Some(None) => parts.push(format!("animation {:#x} (speed {})", u.animation, f32::from_bits(u.anim_speed))),
                None => {
                    if kind == Kind::Trigger {
                        io.scene.trap_model_sync_animation(key, u.animation);
                    }
                    // An item or a trigger.
                    parts.push(format!("animation {:#x} (speed {}; the {} has no anim base)", u.animation, f32::from_bits(u.anim_speed), kind.name()));
                    self.things.tally.animation_unowned += 1;
                }
            }
        }
        // 0x8: HandleServerToPlayerUpdateVisualEffects (the scene shows none of them yet).
        if u.mask & 8 != 0 {
            parts.push(format!("{} visual effects (not drawn)", u.effects.len()));
            self.things.tally.effects_bits += 1;
        }
        // 0x10: the type's block.
        if u.mask & 0x10 != 0
            && let Lockable::Wire { count, bools } = u.lockable
        {
            parts.push(format!("lock block {:?}", &bools[..usize::from(count).min(4)]));
            self.object_lock(kind, key, count, bools, io);
        }
        let tag = self.objects.get(&key).map(|o| o.tag.clone()).filter(|t| !t.is_empty()).or_else(|| io.peek.log_tag(key)).unwrap_or_default();
        self.log.push(format!("ui: client: U {} {key:#x} \"{tag}\" mask {:#x}: {}", kind.name(), u.mask, parts.join("; ")));
    }

    fn object_lock(&mut self, kind: Kind, key: u32, count: u8, bools: [u32; 4], io: &mut ClientIo) {
        let b = |i: usize| bools[i] & 0xff;
        match kind {
            Kind::Door | Kind::Placeable if count == 4 => {
                let l = LockUpdate { a: b(0), open: b(1), c: b(2), d: b(3) };
                let fields = if kind == Kind::Door { [0x118, 0x10c, 0x104, 0x114, 0x124] } else { [0x128, 0x118, 0x110, 0x120, 0x140] };
                let mut h = ObjIo::new(self, io.peek, None, kind, key);
                door_apply::lock_stores(&l, fields, &mut h);
                self.things.tally.locks += 1;
            }
            Kind::Trigger if count == 1 => {
                let bytes = b(0).to_le_bytes();
                let mut h = ObjIo::new(self, io.peek, None, kind, key);
                trigger_apply::apply_trigger_update(key | 0x8000_0000, 0x10, &bytes, &mut h);
                self.things.tally.locks += 1;
            }
            _ => {}
        }
    }
}

/// Why an 'A' or 'U' of an area of effect is declined (its persistent visual effect is not drawn yet).
pub fn aoe_decline() -> Decline {
    Decline::Left("an area of effect's record")
}

// --- the triggers (wave 3) ----------------------------------------------------------------------------------------------

impl RenderClient {
    /// The trigger's 'A' record: a new
    /// CSWCTrigger (the model of its trap, else EMPTY), its name, trap flags, cursor, float, the polygon's vertices
    /// standalone 0.05, and the render list it joins. The client keeps the object and its outline (`ClientObject::vertices`)
    /// for the mines and traps (trigger_client.rs); the scene draws none of it.
    pub(crate) fn trigger_add(&mut self, id: ClientId, body: &CreateBody, io: &mut ClientIo) -> Applied {
        let key = id.raw() & ID_MASK;
        let tag = io.peek.log_tag(key).unwrap_or_default();
        let Some(t) = trigger_apply::TriggerAdd::from_body(id, body) else {
            return Err(Decline::Left("a trigger 'A' without a trigger body"));
        };
        let res = io.scene.own_resources().ok();
        let answer = {
            let mut h = ObjIo::new(self, io.peek, res.as_ref(), Kind::Trigger, key);
            let answer = trigger_apply::apply_trigger_add(&t, false, &mut h);
            let made = h.made;
            h.finish();
            answer.map(|(ok, _)| (ok, made))
        };
        if let Some(res) = res {
            io.scene.vfx.res = Some(res);
        }
        let (ok, made) = answer?;
        if !ok || !made {
            self.log.push(format!("ui: client: A trigger {key:#x} \"{tag}\": the handler answered 0 (the array refused the id)"));
            return Ok(());
        }
        self.tally.made += 1;
        if let Some(o) = self.objects.get_mut(&key) {
            o.tag = tag.clone();
            let vertices = o.vertices.clone();
            self.things.made_trigger(key, &vertices, t.trapped != 0, t.shown != 0, t.hostile != 0, t.float);
            // A trap's model (traps.2da's Model, LoadModel and AttachToScene in the 'A'): trap_fx.rs draws it.
            if t.trapped != 0 {
                let corners: Vec<[f32; 3]> = vertices.iter().map(|v| v.map(f32::from_bits)).collect();
                io.scene.trap_model_add(key, t.trap.unwrap_or(0xff), corners);
            }
        }
        self.log.push(format!(
            "ui: client: A trigger {key:#x} \"{tag}\": {} points, trapped {}{}, cursor {} (the outline is kept; the scene draws none)",
            t.vertices.len(),
            t.trapped,
            t.trap.map_or(String::new(), |r| format!(" (traps.2da row {r}, hostile {})", t.hostile)),
            t.cursor
        ));
        Ok(())
    }

    /// The trigger's 'D' record: out of the render list, then the
    /// trap's explosion (1), its disarm (2) or the object's deletion (any other BYTE).
    pub(crate) fn trigger_delete(&mut self, d: &Deletion, io: &mut ClientIo) -> Applied {
        let key = d.id.raw() & ID_MASK;
        let tag = self.objects.get(&key).map(|o| o.tag.clone()).filter(|t| !t.is_empty()).or_else(|| io.peek.log_tag(key)).unwrap_or_default();
        let how = d.fields[0] as u8;
        let mut bytes = d.id.raw().to_le_bytes().to_vec();
        bytes.push(how);
        let (answer, destroyed) = {
            let mut h = ObjIo::new(self, io.peek, None, Kind::Trigger, key);
            let (answer, _) = trigger_apply::apply_trigger_delete(&bytes, &mut h);
            let destroyed = h.destroyed.take();
            h.finish();
            (answer, destroyed)
        };
        let what = match (answer, how, destroyed.is_some()) {
            (false, _, _) => "the client has no such trigger".to_string(),
            (true, 1, _) => "the trap explodes".to_string(),
            (true, 2, _) => "the trap is disarmed".to_string(),
            (true, _, true) => "removed (the object array's Delete and the destructor)".to_string(),
            _ => "handler answered 1".to_string(),
        };
        self.log.push(format!("ui: client: D trigger {key:#x} \"{tag}\" ({what})"));
        // The handler's effects on the trap's model (trap_fx.rs): BYTE 1 the explosion's sound and the blast queued on
        // it (the trigger stays), 2 the disarm's animation 0x15d queued the same way, any other the model goes with the trigger.
        if answer {
            match how {
                1 => {
                    let at = io.scene.trap_model_position(key).unwrap_or([0.0; 3]);
                    io.scene.trap_explodes(key, io.scene.trap_model_type(key).unwrap_or(0xff), at);
                }
                2 => io.scene.trap_disarmed(key),
                _ => {
                    io.scene.trap_model_delete(key);
                }
            }
        }
        if let Some(o) = destroyed {
            self.objects.insert(o.id, o);
            self.remove(key, "its 'D' destroyed it", io.scene);
        }
        Ok(())
    }
}
