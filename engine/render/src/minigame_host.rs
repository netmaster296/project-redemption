//! tsl-minigame's [`Host`] over the viewer's scene: the swoop and turret minigame run in
//! `redemption`.
//!
//! What the engine keeps in its Gobs (the scene's objects: position, orientation, the part tree, the animation channels, the
//! behaviours on them) the minigame reaches through the Gob's dispatch table; here the scene's instances are the models and this file
//! keeps the rest per Gob in [`Gobs`]:
//!
//! The order of a frame is the game's: the
//! Gobs' last positions kept, the attachments and the behaviours' Control run, the animations' events reported, then
//! [`World::frame`].
//!
//! Not built here: the sounds (every request is logged once by name), the swoop's camera behaviour and obstacles' hit
//! geometry (the swoop race is the back burner), the scene's room for the camera.

use std::collections::VecDeque;

use glam::{Mat4, Vec3};
use tsl_minigame::behavior::Behavior as Mg;
use tsl_minigame::world::World;
use tsl_minigame::{Callback, Gob, Hit, Host, Part, Q4, V3};

use crate::behaviors::{self, Owner};
use crate::camera::Camera;
use crate::head_turn::{from_quat, to_quat};
use crate::scene::Scene;

/// The Aurora camera's handle (the module's camera object): the minigame only keeps and passes it.
const CAMERA: u32 = 1;
/// The scene's handle: the minigame only passes it.
const SCENE: u32 = 1;

/// What the engine answers the area's walk with: the walls and the server's objects. The caller (the
/// viewer's PlayUi) holds the simulation and the walkmesh.
pub trait Area {
    /// : whether the segment (to, from) meets the area's walkmesh or the scene's geometry.
    fn world_hit(&mut self, scene: &Scene, from: V3, to: V3) -> bool;
    /// The walk of the server area's creatures and placeables (a party member is passed over): the first whose model the
    /// segment meets, as its server id.
    fn object_hit(&mut self, scene: &Scene, from: V3, to: V3) -> Option<u32>;
    /// The script event 0xb (user defined) with the bullet's damage posted to a server object
    /// (CServerAIMaster::AddEventDeltaTime(0, 0, object, object, 10, event)).
    fn post_damage(&mut self, object: u32, damage: i32);
}

/// One attachment: the Gob hangs on a part of another.
#[derive(Clone, Debug)]
struct Attach {
    parent: Gob,
    /// The hook part's name, or a part handle's node.
    part: PartRef,
    /// 0 CAurBehaviorAttach, 1 AttachTranslate, 2 AttachRotate, 3 AttachNoOrientation.
    kind: u32,
    /// m_vTranslation / m_vRotation.
    vector: V3,
}

#[derive(Clone, Debug)]
enum PartRef {
    Name(String),
    Node(usize),
}

/// An animation playing on a Gob, for the events it reports.
#[derive(Clone, Debug)]
struct Playing {
    events: Vec<(f32, String)>,
    next: usize,
    elapsed: f32,
    speed: f32,
    length: f32,
    once: bool,
}

#[derive(Clone, Debug, Default)]
struct Rec {
    live: bool,
    model: String,
    instance: Option<usize>,
    position: V3,
    orientation: Q4,
    last: V3,
    attach: Option<Attach>,
    /// The minigame's behaviour on the Gob (its index in the world's and its GetType).
    mg: Option<(usize, u32)>,
    callbacks: Vec<(String, Callback)>,
    playing: Option<Playing>,
    /// A queued animation (flag 0x20): it starts when the one playing has ended.
    queued: Option<(String, f32, u32)>,
}

/// The Gobs the minigame made, by handle (the index plus one).
#[derive(Default)]
pub struct Gobs {
    recs: Vec<Rec>,
    /// Callbacks due, in order (Gob, event, what the minigame registered).
    due: VecDeque<(Gob, String, Callback)>,
    /// The Aurora camera hangs on this Gob's part.
    camera: Option<(Gob, String)>,
    near: f32,
    far: f32,
    angle: f32,
    /// Lines for the viewer's log.
    pub log: Vec<String>,
    /// What was asked once, not repeated: the sounds, the swoop's calls.
    said: std::collections::BTreeSet<String>,
    /// The guns' "fire" animations started (a shot is made when the event of the animation is reported).
    fired: u32,
}

impl Gobs {
    fn rec(&self, gob: Gob) -> Option<&Rec> {
        let r = self.recs.get((gob as usize).checked_sub(1)?)?;
        r.live.then_some(r)
    }

    fn rec_mut(&mut self, gob: Gob) -> Option<&mut Rec> {
        let r = self.recs.get_mut((gob as usize).checked_sub(1)?)?;
        r.live.then_some(r)
    }

    fn once(&mut self, line: String) {
        if self.said.insert(line.clone()) {
            self.log.push(line);
        }
    }

    /// How many Gobs are alive.
    pub fn live(&self) -> usize {
        self.recs.iter().filter(|r| r.live).count()
    }

    /// The world frame of a Gob (its position, orientation w first).
    pub fn frame_of(&self, gob: Gob) -> Option<(V3, Q4)> {
        self.rec(gob).map(|r| (r.position, r.orientation))
    }
}

/// A part's handle: the Gob and the node, packed.
fn part_handle(gob: Gob, node: usize) -> Part {
    (gob << 12) | (node as u32 + 1)
}

fn part_parts(part: Part) -> Option<(Gob, usize)> {
    let node = (part & 0xfff).checked_sub(1)? as usize;
    Some((part >> 12, node))
}

fn matrix(position: V3, orientation: Q4) -> Mat4 {
    Mat4::from_rotation_translation(to_quat(orientation).normalize(), Vec3::from(position))
}

fn frame_of_matrix(m: Mat4) -> (V3, Q4) {
    let (_, q, t) = m.to_scale_rotation_translation();
    (t.to_array(), from_quat(q))
}

/// The Gob a behaviour moves, as behaviors.rs asks.
struct Moved {
    position: V3,
    orientation: Q4,
}

impl Owner for Moved {
    fn position(&self) -> V3 {
        self.position
    }
    fn orientation(&self) -> Q4 {
        self.orientation
    }
    fn set_position(&mut self, p: V3) {
        self.position = p;
    }
    fn set_orientation(&mut self, q: Q4) {
        self.orientation = q;
    }
}

/// The Host the minigame is given for a frame or an input: the scene, the Gobs and the area.
pub struct SceneHost<'a> {
    pub scene: &'a mut Scene,
    pub gobs: &'a mut Gobs,
    pub area: &'a mut dyn Area,
    pub module: &'a str,
}

impl SceneHost<'_> {
    /// The node of a named part in a Gob's model (case-blind).
    fn node(&self, gob: Gob, name: &str) -> Option<usize> {
        let i = self.gobs.rec(gob)?.instance?;
        self.scene.instances.get(i)?.model.find(name)
    }

    /// A node's transform in the instance's model space as the last scene update posed it (the rest pose before the first).
    fn node_matrix(&self, i: usize, node: usize) -> Mat4 {
        let inst = &self.scene.instances[i];
        inst.model_space.get(node).or_else(|| inst.rest_model.get(node)).copied().unwrap_or(Mat4::IDENTITY)
    }

    /// A part's world frame: the Gob's frame times the node's.
    fn part_frame(&self, gob: Gob, node: usize) -> Option<(V3, Q4)> {
        let rec = self.gobs.rec(gob)?;
        let i = rec.instance?;
        Some(frame_of_matrix(matrix(rec.position, rec.orientation) * self.node_matrix(i, node)))
    }

    fn start_animation(&mut self, gob: Gob, name: &str, speed: f32, flags: u32) -> bool {
        let Some(rec) = self.gobs.rec(gob) else { return false };
        let Some(i) = rec.instance else { return false };
        let Some(animation) = crate::anim::find_animation(&self.scene.instances[i].chain, name).cloned() else { return false };
        let events = animation.events.iter().map(|e| (e.time, e.name.clone())).collect();
        let once = flags & 1 != 0;
        if name.eq_ignore_ascii_case("fire") {
            self.gobs.fired += 1;
        }
        let inst = &mut self.scene.instances[i];
        inst.animations = vec![animation.name.clone()];
        inst.clock = 0.0;
        inst.rate = speed;
        inst.once = once;
        inst.then = None;
        inst.weight = 1.0;
        inst.transition = 0.0;
        inst.pose = None;
        if let Some(rec) = self.gobs.rec_mut(gob) {
            rec.playing = Some(Playing { events, next: 0, elapsed: 0.0, speed, length: animation.length, once });
            rec.queued = None;
        }
        true
    }

    /// The scene's update of every Gob (CSWCArea::Update's scene update): the last positions kept, the attachments placed and
    /// the behaviours' Control run, the animations' events collected.
    fn scene_step(&mut self, world: &mut World, dt: f32) {
        for r in self.gobs.recs.iter_mut().filter(|r| r.live) {
            r.last = r.position;
        }
        // The attachments, parents before children (a chain is three deep: track, model, gun).
        for _ in 0..4 {
            for g in 1..=self.gobs.recs.len() as u32 {
                self.place(g, world);
            }
        }
        // The minigame's behaviours' Control, with the base's answer (the attachment found its parent).
        for (gob, index) in world.behavior_gobs.clone() {
            if self.gobs.rec(gob).is_none() {
                continue;
            }
            let base = match world.behaviors.get(index).and_then(Option::as_ref) {
                Some(Mg::Fire(f)) => self.gobs.rec(f.parent).is_some(),
                Some(Mg::Track(t)) => self.gobs.rec(t.parent).is_some(),
                _ => true,
            };
            if !world.control_behavior(self, index, base, dt) {
                if let Some(rec) = self.gobs.rec_mut(gob) {
                    rec.mg = None;
                }
                world.behavior_gobs.retain(|e| e.0 != gob);
            }
        }
        // The animations: their clocks and the events passed.
        for g in 1..=self.gobs.recs.len() as u32 {
            let Some(rec) = self.gobs.rec_mut(g) else { continue };
            let Some(p) = rec.playing.as_mut() else { continue };
            p.elapsed += dt * p.speed;
            let mut fired = Vec::new();
            while p.next < p.events.len() && p.events[p.next].0 <= p.elapsed {
                fired.push(p.events[p.next].1.clone());
                p.next += 1;
            }
            if !p.once && p.length > 0.0 && p.elapsed >= p.length {
                p.elapsed %= p.length;
                p.next = 0;
            }
            let ended = p.once && p.elapsed >= p.length;
            let callbacks = rec.callbacks.clone();
            for event in fired {
                for (on, cb) in &callbacks {
                    if on == "*" || on.eq_ignore_ascii_case(&event) {
                        self.gobs.due.push_back((g, event.clone(), *cb));
                    }
                }
            }
            if ended {
                let queued = self.gobs.rec_mut(g).and_then(|r| {
                    r.playing = None;
                    r.queued.take()
                });
                if let Some((name, speed, flags)) = queued {
                    self.start_animation(g, &name, speed, flags & !0x20);
                }
            }
        }
    }

    /// One Gob's attachment (the base Control of the attach kinds): placed on the part's world frame.
    fn place(&mut self, gob: Gob, world: &World) {
        let Some(rec) = self.gobs.rec(gob) else { return };
        // The attachment: its own, or the Fire / TrackAndFire behaviour's (they are CAurBehaviorAttach).
        let attach = match (rec.mg, &rec.attach) {
            (Some((index, _)), _) => match world.behaviors.get(index).and_then(Option::as_ref) {
                Some(Mg::Fire(f)) => Some(Attach { parent: f.parent, part: part_node(f.part), kind: 0, vector: [0.0; 3] }),
                Some(Mg::Track(t)) => Some(Attach { parent: t.parent, part: part_node(t.part), kind: 0, vector: [0.0; 3] }),
                _ => None,
            },
            (None, Some(a)) => Some(a.clone()),
            (None, None) => None,
        };
        let Some(attach) = attach else { return };
        let node = match &attach.part {
            PartRef::Node(n) => Some(*n),
            PartRef::Name(name) => self.node(attach.parent, name),
        };
        let frame = node.and_then(|n| self.part_frame(attach.parent, n));
        let mut owner = Moved { position: rec.position, orientation: rec.orientation };
        match attach.kind {
            3 => {
                behaviors::attach_no_orientation(&mut owner, frame, false);
            }
            kind => {
                if behaviors::attach(&mut owner, frame, false) != behaviors::Placement::Placed {
                    return;
                }
                if kind == 1 {
                    behaviors::attach_translate(&mut owner, attach.vector, false, true);
                } else if kind == 2 {
                    behaviors::attach_rotate(&mut owner, attach.vector);
                }
            }
        }
        if let Some(rec) = self.gobs.rec_mut(gob) {
            rec.position = owner.position;
            rec.orientation = owner.orientation;
        }
    }

    /// The Gobs' frames to the scene's instances (Gob::SetPosition and SetOrientation are the Gob's own in the engine: the
    /// instance is drawn where the Gob is).
    fn sync(&mut self) {
        for r in self.gobs.recs.iter().filter(|r| r.live) {
            let Some(i) = r.instance else { continue };
            let inst = &mut self.scene.instances[i];
            inst.base = matrix(r.position, r.orientation);
            inst.placed.position = r.position;
            inst.hidden = false;
            // Keep minigame Gobs (turret barrel, crosshair, projectiles) visible even after a
            // distant cutscene camera (e.g. `106percut`) triggered walkmesh occlusion in `step_sight`.
            inst.sight.visible = true;
        }
    }

    /// Gob dispatch table of the instance and what hangs on it (a head, a weapon): see Area::object_hit.
    pub fn camera_frame(&self) -> Option<(V3, Q4)> {
        let (gob, part) = self.gobs.camera.as_ref()?;
        let node = self.node(*gob, part)?;
        self.part_frame(*gob, node)
    }
}

fn part_node(part: Part) -> PartRef {
    match part_parts(part) {
        Some((_, node)) => PartRef::Node(node),
        None => PartRef::Node(0),
    }
}

impl Host for SceneHost<'_> {
    fn play_animation(&mut self, gob: Gob, name: Option<&str>, speed: f32, flags: u32) -> bool {
        let Some(name) = name else {
            // PlayAnimation with no name: what played stops.
            if let Some(rec) = self.gobs.rec_mut(gob) {
                rec.playing = None;
                rec.queued = None;
                if let Some(i) = rec.instance {
                    self.scene.instances[i].animations.clear();
                }
            }
            return false;
        };
        let Some(rec) = self.gobs.rec(gob) else { return false };
        let exists = rec.instance.is_some_and(|i| crate::anim::find_animation(&self.scene.instances[i].chain, name).is_some());
        if !exists {
            return false;
        }
        // Flag 0x20: queued under the one playing, which must end first.
        if flags & 0x20 != 0 && rec.playing.as_ref().is_some_and(|p| p.once && p.elapsed < p.length) {
            if let Some(rec) = self.gobs.rec_mut(gob) {
                rec.queued = Some((name.to_string(), speed, flags));
            }
            return true;
        }
        self.start_animation(gob, name, speed, flags)
    }

    fn behavior(&mut self, gob: Gob, kind: u32) -> Option<u32> {
        let rec = self.gobs.rec(gob)?;
        let have = match (rec.mg, &rec.attach) {
            (Some((_, k)), _) => Some(k),
            (None, Some(a)) => Some(attach_type(a.kind)),
            _ => None,
        }?;
        (kind == u32::MAX || kind == have).then_some(gob)
    }

    fn behavior_type(&mut self, behavior: u32) -> u32 {
        let Some(rec) = self.gobs.rec(behavior) else { return 0 };
        match (rec.mg, &rec.attach) {
            (Some((_, k)), _) => k,
            (None, Some(a)) => attach_type(a.kind),
            _ => 0,
        }
    }

    fn set_behavior_translation(&mut self, behavior: u32, translation: V3) {
        if let Some(a) = self.gobs.rec_mut(behavior).and_then(|r| r.attach.as_mut()) {
            a.vector = translation;
        }
    }

    fn new_object(&mut self, model: &str) -> Gob {
        let model = model.to_ascii_lowercase();
        let Some(instance) = self.scene.fx_spawn(&model) else {
            self.gobs.once(format!("minigame: the model {model} is not in the install (NewCAurObject gave none)"));
            return 0;
        };
        self.scene.instances[instance].hidden = false;
        self.gobs.recs.push(Rec { live: true, model, instance: Some(instance), orientation: [1.0, 0.0, 0.0, 0.0], ..Rec::default() });
        self.gobs.recs.len() as Gob
    }

    fn delete_object(&mut self, gob: Gob) {
        let Some(rec) = self.gobs.rec_mut(gob) else { return };
        rec.live = false;
        let instance = rec.instance.take();
        if let Some(i) = instance {
            self.scene.fx_release(i);
        }
    }

    fn object_name(&mut self, gob: Gob) -> String {
        self.gobs.rec(gob).map(|r| r.model.clone()).unwrap_or_default()
    }

    fn register_callback(&mut self, gob: Gob, event: &str, callback: Callback) {
        if let Some(rec) = self.gobs.rec_mut(gob) {
            rec.callbacks.push((event.to_string(), callback));
        }
    }

    fn attach_to_scene(&mut self, _gob: Gob, _scene: u32) {}

    fn attach(&mut self, gob: Gob, parent: Gob, hook: Option<&str>, kind: u32) {
        let Some(rec) = self.gobs.rec_mut(gob) else { return };
        if parent == 0 {
            // (0, None, 0): detached.
            rec.attach = None;
            return;
        }
        rec.attach = Some(Attach { parent, part: PartRef::Name(hook.unwrap_or("").to_string()), kind, vector: [0.0; 3] });
        rec.mg = None;
    }

    fn attach_to_part(&mut self, gob: Gob, parent: Gob, part: Part) {
        let Some(rec) = self.gobs.rec_mut(gob) else { return };
        rec.attach = Some(Attach { parent, part: part_node(part), kind: 0, vector: [0.0; 3] });
    }

    fn detach(&mut self, gob: Gob) {
        if let Some(rec) = self.gobs.rec_mut(gob) {
            rec.attach = None;
        }
    }

    fn set_position(&mut self, gob: Gob, p: V3) {
        if let Some(rec) = self.gobs.rec_mut(gob) {
            if rec.position == [0.0; 3] && rec.last == [0.0; 3] {
                rec.last = p;
            }
            rec.position = p;
        }
    }

    fn set_orientation(&mut self, gob: Gob, q: Q4) {
        if let Some(rec) = self.gobs.rec_mut(gob) {
            rec.orientation = q;
        }
    }

    fn position(&mut self, gob: Gob) -> V3 {
        self.gobs.rec(gob).map_or([0.0; 3], |r| r.position)
    }

    fn orientation(&mut self, gob: Gob) -> Q4 {
        self.gobs.rec(gob).map_or([1.0, 0.0, 0.0, 0.0], |r| r.orientation)
    }

    fn last_position(&mut self, gob: Gob) -> V3 {
        self.gobs.rec(gob).map_or([0.0; 3], |r| r.last)
    }

    fn part(&mut self, gob: Gob, name: &str) -> Option<Part> {
        self.node(gob, name).map(|n| part_handle(gob, n))
    }

    fn part_position(&mut self, part: Part) -> V3 {
        let Some((gob, node)) = part_parts(part) else { return [0.0; 3] };
        let Some(i) = self.gobs.rec(gob).and_then(|r| r.instance) else { return [0.0; 3] };
        self.node_matrix(i, node).w_axis.truncate().to_array()
    }

    fn gun_attach_points(&mut self, gob: Gob) -> Vec<(Part, String)> {
        let Some(i) = self.gobs.rec(gob).and_then(|r| r.instance) else { return Vec::new() };
        self.scene.instances[i]
            .model
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.name.len() >= 7 && n.name.as_bytes()[..7].eq_ignore_ascii_case(b"gunbank"))
            .map(|(n, node)| (part_handle(gob, n), node.name.clone()))
            .collect()
    }

    fn hit_check(&mut self, gob: Gob, _part: Part, from: V3, to: V3) -> Option<Hit> {
        // Gob dispatch table : the segment against the model's geometry. Only the swoop's obstacles ask (the back burner): the
        // point, with no normal.
        let i = self.gobs.rec(gob)?.instance?;
        self.scene.instance_ray(i, Vec3::from(from), Vec3::from(to)).map(|p| Hit { position: p.to_array(), normal: [0.0; 3], part: String::new() })
    }

    fn part_world(&mut self, gob: Gob, name: &str) -> Option<(V3, Q4)> {
        let node = self.node(gob, name)?;
        self.part_frame(gob, node)
    }

    fn scene_of(&mut self, _gob: Gob) -> u32 {
        SCENE
    }

    fn set_behavior(&mut self, gob: Gob, behavior: Option<usize>) {
        if let Some(rec) = self.gobs.rec_mut(gob) {
            match behavior {
                Some(index) => {
                    rec.mg = Some((index, 0));
                    rec.attach = None;
                }
                None => rec.mg = None,
            }
        }
    }

    fn set_behavior_kind(&mut self, gob: Gob, kind: u32) {
        if let Some(rec) = self.gobs.rec_mut(gob)
            && let Some(mg) = rec.mg.as_mut()
        {
            mg.1 = kind;
        }
    }

    fn attach_behavior(&mut self, gob: Gob, parent: Gob, part: Part) {
        if let Some(rec) = self.gobs.rec_mut(gob) {
            rec.mg = None;
            rec.attach = Some(Attach { parent, part: part_node(part), kind: 0, vector: [0.0; 3] });
        }
    }

    fn obstacle_hit(&mut self, gob: Gob) {
        // Gob dispatch table on a model a bullet hit: the obstacle's reaction (the swoop's).
        let name = self.object_name(gob);
        self.gobs.once(format!("minigame: an obstacle ({name}) was hit: its hit reaction is not built"));
    }

    fn run_script(&mut self, script: &str, object: u32) {
        self.gobs.log.push(format!("minigame: the script {script} for the minigame object {object} is not run (the minigame's scripts are not wired to the script host)"));
    }

    /// CExoSound::PlayOneShotSound(name, group, 0, volume, 0, 0) (the gun bank's fire in group 0x17, a
    /// follower's death sound, OnDeath : 100, or 0x7f for "mgs_accelpad"): through the viewer's sound (sound_calls.rs
    /// `OneShot2d`, played by sound.rs with --sound) with the caller's volume ( sets it when it is not 0: the fire's 0
    /// keeps the source's 127). One line per sound name. With no sound open (`sound_calls::enabled` is false) nothing is
    /// queued and the line says so; a call is never held back.
    fn play_sound(&mut self, name: &str, group: u8, volume: u8) {
        if crate::sound_calls::enabled() {
            crate::sound_calls::push(crate::sound_calls::Call::OneShot2d { sound: name.to_string(), group, volume });
            self.gobs.once(format!("minigame: sound {name} (group {group:#x}, volume {volume}) played (PlayOneShotSound)"));
        } else {
            self.gobs.once(format!("minigame: sound {name} (group {group:#x}, volume {volume}) asked, not played: the viewer's sound is off (no --sound)"));
        }
    }

    /// CExoSound::Play3DOneShotSound(name, position, 0, group, 0, 0, 0, 0) (a bullet's collision sound, the tracking gun's
    /// fire in group 0x18): through the viewer's sound (sound_calls.rs `OneShot`). One line per sound name.
    fn play_sound_3d(&mut self, name: &str, position: V3, group: u8) {
        if crate::sound_calls::enabled() {
            crate::sound_calls::push(crate::sound_calls::Call::OneShot { sound: name.to_string(), at: position, group, pitch: 0.0 });
            self.gobs.once(format!("minigame: sound {name} (3D, group {group:#x}) played (Play3DOneShotSound)"));
        } else {
            self.gobs.once(format!("minigame: sound {name} (3D, group {group:#x}) asked, not played: the viewer's sound is off (no --sound)"));
        }
    }

    fn module_name(&mut self) -> String {
        self.module.to_string()
    }

    fn area_scene(&mut self, _area: u32) -> u32 {
        SCENE
    }

    fn camera_attach_behavior(&mut self, _camera: u32, gob: Gob, part: Part) {
        // The swoop's camera hangs on the first "camerahook" part (a CAurBehaviorAttach).
        if let Some((_, node)) = part_parts(part) {
            let name = self.gobs.rec(gob).and_then(|r| r.instance).and_then(|i| self.scene.instances[i].model.nodes.get(node).map(|n| n.name.clone()));
            self.gobs.camera = name.map(|n| (gob, n));
        }
    }

    fn camera_attach_hook(&mut self, _camera: u32, gob: Gob, hook: &str) {
        self.gobs.camera = (gob != 0).then(|| (gob, hook.to_string()));
    }

    fn camera_clip(&mut self, _camera: u32, near: f32, far: f32) {
        self.gobs.near = near;
        self.gobs.far = far;
    }

    fn camera_view_angle(&mut self, _camera: u32, angle: f32) {
        self.gobs.angle = angle;
    }

    /// CSWMiniGame::Go: CExoStreamingSoundSource::Play(name, 8, 0, 1, 0) on the minigame's looping music source
    /// through the viewer's sound (sound_calls.rs `MinigameMusic`, sound.rs and ui_audio.rs `minigame_music`).
    fn play_music(&mut self, name: &str) {
        if crate::sound_calls::enabled() {
            crate::sound_calls::push(crate::sound_calls::Call::MinigameMusic(Some(name.to_string())));
            self.gobs.once(format!("minigame: the music {name:?} asked of the sound (its looping source)"));
        } else {
            self.gobs.once(format!("minigame: the music {name:?} is asked, not played: the viewer's sound is off (no --sound)"));
        }
    }

    /// CSWMiniGame's destructor (play.rs): the music source deleted, its stream stopped. No `enabled` test of its own:
    /// `sound_calls::push` queues nothing while the viewer's sound is off (round 5b's RQB-08 asked for one; it would repeat that).
    fn delete_music(&mut self, _music: u32) {
        crate::sound_calls::push(crate::sound_calls::Call::MinigameMusic(None));
    }

    fn set_global_boolean(&mut self, name: &str, value: bool) {
        self.gobs.log.push(format!("minigame: the global {name} set to {value} is not written (the minigame is not wired to the globals)"));
    }

    fn world_hit(&mut self, from: V3, to: V3) -> bool {
        let (scene, area) = (&*self.scene, &mut *self.area);
        area.world_hit(scene, from, to)
    }

    /// The whole walk of the server area's objects is the viewer's (`Area::object_hit` over the simulation's creatures and
    /// placeables), not the game's call-by-call walk (`World::area_walk`'s default).
    fn area_walk_whole(&mut self, bullet: Gob) -> Option<Option<u32>> {
        let (to, from) = (self.position(bullet), self.last_position(bullet));
        if from == [0.0; 3] {
            return Some(None);
        }
        let (scene, area) = (&*self.scene, &mut *self.area);
        Some(area.object_hit(scene, from, to))
    }

    fn post_bullet_damage(&mut self, object: u32, damage: i32) {
        self.area.post_damage(object, damage);
    }

    fn rand(&mut self) -> i32 {
        self.scene.rand.rand()
    }
}

/// GetType of an attachment kind (behaviors.rs).
fn attach_type(kind: u32) -> u32 {
    match kind {
        1 => behaviors::TYPE_ATTACH_TRANSLATE,
        2 => behaviors::TYPE_ATTACH_ROTATE,
        3 => behaviors::TYPE_ATTACH_NO_ORIENTATION,
        _ => behaviors::TYPE_ATTACH,
    }
}

/// The minigame running in the viewer: the game, its Gobs and what the input of the frame asked.
pub struct Session {
    pub world: World,
    pub gobs: Gobs,
    pub module: String,
    /// Frames run.
    pub frames: u64,
    /// The player's shots fired, and presses that found the gun cooling.
    pub shots: u32,
    pub cooling: u32,
}

/// ProcessInput's divisor of the mouse's travel: a travel of this many pixels in a frame is a full
/// deflection of the mouse axis. (CExoInput's and its divisor, 100.0, are the mouse look's: they are
/// not on this path.)
pub const MOUSE_DIVISOR: f32 = 20.0;

/// What ProcessInput's turret branch reads each frame, as the input
/// layer gives it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Axes {
    /// through : the connected pads' left sticks summed (x, y); (0, 0) with no pad.
    pub pad: (f32, f32),
    /// The keys' two axes (the held-to-1 sums of two PollInput(.., 1) each): x is events 0x11e and 0x11b (the arrows' left and
    /// right, and A and D), z is 0x11d and 0x11a (the arrows' up and down, and W and S).
    pub keys: (f32, f32),
    /// PollInput(0x17, 1) and PollInput(0x18, 1): the cursor's travel since the last poll in pixels (kind 3 axes with no scale: the
    /// position the window messages last gave less the one at the poll before; the window's y runs down the screen).
    pub mouse: (f32, f32),
}

/// `-1 ..= 1`, ProcessInput's clamp of a mouse axis.
fn clamp_unit(v: f32) -> f32 {
    v.clamp(-1.0, 1.0)
}

impl Session {
    /// the game's set-up at the area's load: CSWCArea::LoadArea's game (the constructor, AddTrack for each of the layout's tracks
    /// AddObstacle for each obstacle, CSWMiniGame::Load from the area's "MiniGame" struct). The game is made whatever the input
    /// class is; SetInputClass(1)'s SetCamera and Go are [`Session::go`]. `layout` is the area's.lyt (tracks and obstacles).
    pub fn start(scene: &mut Scene, area: &mut dyn Area, are: &[u8], layout: Option<&[u8]>, module: &str) -> Result<Session, String> {
        let file = tsl_world::gff::File::new(are).ok_or("the area file is too short")?;
        let mut gobs = Gobs { near: 0.1, far: 100.0, angle: 65.0, ..Gobs::default() };
        let mut host = SceneHost { scene, gobs: &mut gobs, area, module };
        let mut world = World { game: tsl_minigame::play::new_game(&mut host, SCENE), ..World::default() };
        if let Some(l) = layout {
            let l = tsl_formats::lyt::Layout::parse_lenient(l).map_err(|e| format!("the layout: {e}"))?;
            for t in &l.tracks {
                world.add_track(&tsl_minigame::objects::resref(&t.model.to_string()), t.position);
            }
            for o in &l.obstacles {
                world.add_obstacle(&mut host, &tsl_minigame::objects::resref(&o.model.to_string()), o.position);
            }
        }
        world.load(&file, &mut host).map_err(|e| format!("CSWMiniGame::Load stopped: {e:?}"))?;
        Ok(Session { world, gobs, module: module.to_string(), frames: 0, shots: 0, cooling: 0 })
    }

    /// CClientExoAppInternal::SetInputClass(1): the module's camera (CSWMiniGame::SetCamera), then Go.
    pub fn go(&mut self, scene: &mut Scene, area: &mut dyn Area) {
        let (world, mut host) = self.host(scene, area);
        world.set_camera(&mut host, CAMERA);
        world.go_game(&mut host);
    }

    fn host<'a>(&'a mut self, scene: &'a mut Scene, area: &'a mut dyn Area) -> (&'a mut World, SceneHost<'a>) {
        (&mut self.world, SceneHost { scene, gobs: &mut self.gobs, area, module: &self.module })
    }

    /// The minigame's frame: the scene's step, the callbacks it raised, then.
    pub fn frame(&mut self, scene: &mut Scene, area: &mut dyn Area, dt: f32) {
        self.frames += 1;
        let (world, mut host) = self.host(scene, area);
        host.scene_step(world, dt);
        // The callbacks the animations raised (a gun's fire0 makes a bullet; its Control runs from the next frame).
        let mut guard = 0;
        while let Some((gob, event, cb)) = host.gobs.due.pop_front() {
            world.callback(&mut host, gob, &event, cb);
            guard += 1;
            if guard > 256 {
                host.gobs.due.clear();
                host.gobs.log.push("minigame: more than 256 callbacks in one frame, the rest dropped".to_string());
            }
        }
        world.frame(&mut host, dt);
        host.sync();
    }

    pub fn aim(&mut self, scene: &mut Scene, area: &mut dyn Area, axes: &Axes, reversed_y: bool, dt: f32) {
        if self.world.game.kind != 2 {
            return;
        }
        let (world, mut host) = self.host(scene, area);
        world.game.steer_xz(axes.pad.0, if reversed_y { -axes.pad.1 } else { axes.pad.1 }, dt);
        let mut keys = [axes.keys.0, 0.0, if reversed_y { -axes.keys.1 } else { axes.keys.1 }];
        world.game.steer(&mut keys, dt);
        let mx = clamp_unit(axes.mouse.0 / MOUSE_DIVISOR);
        let my = clamp_unit(-axes.mouse.1 / MOUSE_DIVISOR);
        world.game.mouse(mx, if reversed_y { -my } else { my }, dt);
        let id = world.game.player;
        let (game, objects, globals) = (&mut world.game, &mut world.objects, &mut world.globals);
        let player = id.and_then(|id| objects.player_mut(id));
        game.lean_step(player, &mut host, globals, dt);
        host.sync();
    }

    /// : every bank of the player fires. Whether a gun began
    /// its "fire" animation (the bullet is made when the animation's event is reported, in the next frame).
    pub fn fire(&mut self, scene: &mut Scene, area: &mut dyn Area) -> bool {
        let Some(id) = self.world.game.player else { return false };
        let before = self.gobs.fired;
        let (world, mut host) = self.host(scene, area);
        world.player_fire(&mut host, id);
        let fired = self.gobs.fired > before;
        if fired {
            self.shots += 1;
        } else {
            self.cooling += 1;
        }
        fired
    }

    /// The camera the minigame gives the scene: the hook part's world frame (an Aurora camera looks down its -Z, +Y up), the
    /// view angle and the clip planes of the game.
    pub fn camera(&mut self, scene: &mut Scene, area: &mut dyn Area) -> Option<Camera> {
        let (_, host) = self.host(scene, area);
        let (position, orientation) = host.camera_frame()?;
        let q = to_quat(orientation);
        let at = Vec3::from(position);
        let mut c = Camera::looking_at(at, at + q * Vec3::NEG_Z);
        let (near, far, angle) = (host.gobs.near, host.gobs.far, host.gobs.angle);
        c.near = near;
        c.far = far;
        if angle > 0.0 {
            c.fov = angle;
        }
        Some(c)
    }

    /// The lines the host logged since the last call.
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.gobs.log)
    }

    /// The minigame's bullets in flight and the player's offset (the turret's aim), for the log.
    pub fn status(&self) -> String {
        format!("bullets {}, aim {:?}, gobs {}", self.world.game.bullets.len(), self.offset(), self.gobs.live())
    }

    /// The turret's aim: the player's offset (x the pitch, z the turn, in degrees).
    pub fn offset(&self) -> Option<[f32; 3]> {
        self.world.game.player.and_then(|p| self.world.objects.get(p, tsl_minigame::world::Cast::Player)).and_then(|o| o.player()).map(|p| p.offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::Resources;

    /// The area's answers: no wall, and an object (a server id) met where the bullet's step ends beyond `y`.
    struct Fake {
        object_beyond_y: f32,
        damage: Vec<(u32, i32)>,
    }

    impl Area for Fake {
        fn world_hit(&mut self, _scene: &Scene, _from: V3, _to: V3) -> bool {
            false
        }
        fn object_hit(&mut self, _scene: &Scene, _from: V3, to: V3) -> Option<u32> {
            (to[1] > self.object_beyond_y).then_some(0x51)
        }
        fn post_damage(&mut self, object: u32, damage: i32) {
            self.damage.push((object, damage));
        }
    }

    fn empty_area() -> crate::area::Area {
        crate::area::Area {
            sim: None,
            module: String::new(),
            name: "minigame test".into(),
            layout: Default::default(),
            visibility: None,
            lighting: Default::default(),
            rooms: Vec::new(),
            objects: Vec::new(),
            entry: None,
            warnings: Vec::new(),
            head_tracks: Default::default(),
            creature_audio: Default::default(),
        }
    }

    /// An empty scene that can make models (107PER's own resources), and 107PER's ARE and LYT.
    fn files() -> Option<(Scene, Vec<u8>, Vec<u8>)> {
        let game = std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from).or_else(crate::steam_install).filter(|g| g.join("chitin.key").is_file());
        let Some(game) = game else {
            eprintln!("no install (TSL_GAME_DIR or Steam's library); skipped");
            return None;
        };
        let pack = crate::resources::DEFAULT_TEXTURE_PACK;
        let mut res = Resources::new(&game, Some("107per"), pack).map_err(|e| eprintln!("resources: {e}")).ok()?;
        let are = res.read("107per", "are").map_err(|e| eprintln!("107per.are: {e}")).ok().flatten();
        let lyt = res.read("107per", "lyt").map_err(|e| eprintln!("107per.lyt: {e}")).ok().flatten();
        let (Some(are), Some(lyt)) = (are, lyt) else {
            eprintln!("107per.are or .lyt not found; skipped");
            return None;
        };
        let mut scene = Scene::build(&mut res, &empty_area(), 0.0);
        scene.set_vfx_source(game, Some("107per".into()), pack.to_string());
        Some((scene, are, lyt))
    }

    const DT: f32 = 1.0 / 30.0;

    #[test]
    fn a_part_handle_names_its_gob_and_node() {
        for (gob, node) in [(1, 0), (7, 3), (0xfffff, 0xffe)] {
            assert_eq!(part_parts(part_handle(gob, node)), Some((gob, node)));
        }
        assert_eq!(part_parts(0), None, "no part");
    }

    /// CSWMiniGame::Load of 107PER's MiniGame struct (Type 2: the turret) builds the track, the player's model, the camera hook
    /// and the gun; the camera is the hook model's "camerahook" part on the track the layout places (5.45, 14.1252, 1.90141).
    #[test]
    fn the_turret_of_107per_is_built_and_the_camera_hangs_on_its_hook() {
        let Some((mut scene, are, lyt)) = files() else { return };
        let mut area = Fake { object_beyond_y: f32::MAX, damage: Vec::new() };
        let mut session = Session::start(&mut scene, &mut area, &are, Some(&lyt), "107per").expect("the game starts");
        session.go(&mut scene, &mut area);
        assert_eq!(session.world.game.kind, 2, "the turret");
        assert_eq!(session.world.game.tracks.len(), 2, "107PERD and 107PERA");
        assert_eq!(session.gobs.live(), 4, "the track 107pera, the camera hook 107perd, the player's model 107perf and its gun 107pere");
        session.frame(&mut scene, &mut area, DT);
        let camera = session.camera(&mut scene, &mut area).expect("the camera hangs on the hook's camerahook part");
        let at = camera.position;
        assert!((at.x - 5.45).abs() < 0.01 && (at.y - 13.62).abs() < 0.01 && (at.z - 1.96).abs() < 0.01, "{at:?}");
        assert!((camera.yaw - 90.0).abs() < 0.5 && camera.pitch.abs() < 0.5, "looking down +Y: yaw {} pitch {}", camera.yaw, camera.pitch);
        assert_eq!((camera.fov, camera.near, camera.far), (45.0, 0.1, 400.0), "CameraViewAngle, Near_Clip and Far_Clip");
    }

    /// The mouse axes as ProcessInput gives (the travel x over 20, `-y / 20`): a cursor moved left turns the turret
    /// left (the camera's yaw grows), as moves the offset along the mouse axis 3 (z, degrees).
    #[test]
    fn the_mouse_turns_the_turret() {
        let Some((mut scene, are, lyt)) = files() else { return };
        let mut area = Fake { object_beyond_y: f32::MAX, damage: Vec::new() };
        let mut session = Session::start(&mut scene, &mut area, &are, Some(&lyt), "107per").expect("the game starts");
        session.go(&mut scene, &mut area);
        let mouse = |x: f32, y: f32| Axes { mouse: (x, y), ..Axes::default() };
        for _ in 0..30 {
            session.aim(&mut scene, &mut area, &mouse(-6.0, 0.0), false, DT);
            session.frame(&mut scene, &mut area, DT);
        }
        let camera = session.camera(&mut scene, &mut area).unwrap();
        // 6 px of the 20 px divisor is 0.3 of the 75 degrees a second: 30 frames (a second) turn it 22.5 degrees, and the mouse
        // alone does it.
        assert!((camera.yaw - 112.5).abs() < 0.1, "{}", camera.yaw);
        // Held right, it turns back; the tunnel (z from -135 to 70 degrees) stops it.
        for _ in 0..400 {
            session.aim(&mut scene, &mut area, &mouse(20.0, 0.0), false, DT);
            session.frame(&mut scene, &mut area, DT);
        }
        let camera = session.camera(&mut scene, &mut area).unwrap();
        assert!((camera.yaw - (90.0 - 135.0)).abs() < 1.5, "stopped by the tunnel's z limit: {}", camera.yaw);
    }

    /// The y of the mouse: PollInput(0x18, 1) is the window's y (down is positive), ProcessInput divides its negation by 20, and
    /// takes the result off the offset's x. With the "Reverse Minigame YAxis" option off (the install's ini) a cursor
    /// moved UP the screen therefore pitches the turret down, as a stick pulled back would, and the option turns it round.
    #[test]
    fn the_mouse_y_is_expected_not_the_eyes() {
        let Some((mut scene, are, lyt)) = files() else { return };
        let mut pitch_after = |travel_y: f32, reversed: bool| {
            let mut area = Fake { object_beyond_y: f32::MAX, damage: Vec::new() };
            let mut session = Session::start(&mut scene, &mut area, &are, Some(&lyt), "107per").expect("the game starts");
            session.go(&mut scene, &mut area);
            let axes = Axes { mouse: (0.0, travel_y), ..Axes::default() };
            for _ in 0..15 {
                session.aim(&mut scene, &mut area, &axes, reversed, DT);
                session.frame(&mut scene, &mut area, DT);
            }
            let pitch = session.camera(&mut scene, &mut area).unwrap().pitch;
            drop(session);
            pitch
        };
        let up = pitch_after(-6.0, false);
        let down = pitch_after(6.0, false);
        let up_reversed = pitch_after(-6.0, true);
        eprintln!("pitch after 15 frames: cursor up {up}, cursor down {down}, cursor up with the option {up_reversed}");
        assert!(up < -1.0 && down > 1.0, "the cursor up turns the turret down: {up}, the cursor down turns it up: {down}");
        assert!(up_reversed > 1.0, "the option turns it round: {up_reversed}");
        assert!((up + down).abs() < 0.01, "the same size either way");
    }

    /// is the pads' stick, not the mouse: a travel of the mouse on the pad's axes does nothing, and the pad's x and the
    /// keys' x turn the turret as the mouse's does.
    #[test]
    fn the_pad_and_the_keys_steer_and_the_mouse_is_only_the_axes_of_the_mouse() {
        let Some((mut scene, are, lyt)) = files() else { return };
        let mut yaw_after = |axes: Axes| {
            let mut area = Fake { object_beyond_y: f32::MAX, damage: Vec::new() };
            let mut session = Session::start(&mut scene, &mut area, &are, Some(&lyt), "107per").expect("the game starts");
            session.go(&mut scene, &mut area);
            for _ in 0..10 {
                session.aim(&mut scene, &mut area, &axes, false, DT);
                session.frame(&mut scene, &mut area, DT);
            }
            let yaw = session.camera(&mut scene, &mut area).unwrap().yaw;
            drop(session);
            yaw
        };
        let rest = yaw_after(Axes::default());
        let pad = yaw_after(Axes { pad: (0.5, 0.0), ..Axes::default() });
        let keys = yaw_after(Axes { keys: (0.5, 0.0), ..Axes::default() });
        eprintln!("yaw after 10 frames: rest {rest}, pad x {pad}, keys x {keys}");
        assert!((rest - 90.0).abs() < 0.01, "nothing asked, nothing moved: {rest}");
        assert!((pad - rest).abs() > 1.0, "the pad's x steers: {pad}");
        assert!((keys - rest).abs() > 1.0, "the keys' x steer: {keys}");
    }

    /// The keys' z axis through : W (z -1, as the input layer reads it) turns the turret up and S down; with the
    /// "Reverse Minigame YAxis" option the keys' z is negated too (ProcessInput negates it before the call), so W turns down.
    #[test]
    fn w_turns_the_turret_up_and_the_option_turns_the_keys_round() {
        let Some((mut scene, are, lyt)) = files() else { return };
        let mut pitch_after = |z: f32, reversed: bool| {
            let mut area = Fake { object_beyond_y: f32::MAX, damage: Vec::new() };
            let mut session = Session::start(&mut scene, &mut area, &are, Some(&lyt), "107per").expect("the game starts");
            session.go(&mut scene, &mut area);
            for _ in 0..15 {
                session.aim(&mut scene, &mut area, &Axes { keys: (0.0, z), ..Axes::default() }, reversed, DT);
                session.frame(&mut scene, &mut area, DT);
            }
            session.camera(&mut scene, &mut area).unwrap().pitch
        };
        let (w, s, w_reversed) = (pitch_after(-1.0, false), pitch_after(1.0, false), pitch_after(-1.0, true));
        eprintln!("pitch after 15 frames: W {w}, S {s}, W with the option {w_reversed}");
        assert!(w > 5.0 && s < -5.0, "W turns up, S down: {w}, {s}");
        assert!(w_reversed < -5.0, "the option negates the keys' z as well: {w_reversed}");
    }

    /// CSWMiniGame::Load makes the game at the area's load whatever the input class is: a second visit to 107PER, whose class a
    /// script has put at 0, still has the turret's Gobs (the track, the camera hook, the player's model and its gun); only
    /// SetInputClass(1)'s SetCamera and Go give it the camera.
    #[test]
    fn the_game_is_loaded_before_it_goes() {
        let Some((mut scene, are, lyt)) = files() else { return };
        let mut area = Fake { object_beyond_y: f32::MAX, damage: Vec::new() };
        let mut session = Session::start(&mut scene, &mut area, &are, Some(&lyt), "107per").expect("the game loads");
        assert_eq!(session.gobs.live(), 4, "the Gobs are there before Go");
        session.frame(&mut scene, &mut area, DT);
        assert!(session.camera(&mut scene, &mut area).is_none(), "no SetCamera yet: the camera is not on the hook");
        session.go(&mut scene, &mut area);
        session.frame(&mut scene, &mut area, DT);
        assert!(session.camera(&mut scene, &mut area).is_some(), "after SetInputClass(1) the camera hangs on the hook");
    }

    /// The fire button makes a bolt at the gun's bullethook0 that flies along the turret's y axis at the bank's speed plus the
    /// player's (0.2 + 100), and a bolt that meets an object posts the bullet's Damage (300) to it and is gone; the gun's
    /// cooldown (Rate_Of_Fire 0.06 s) holds back a press the next frame.
    #[test]
    fn a_shot_flies_and_a_hit_posts_the_bullets_damage() {
        let Some((mut scene, are, lyt)) = files() else { return };
        let mut area = Fake { object_beyond_y: 25.0, damage: Vec::new() };
        let mut session = Session::start(&mut scene, &mut area, &are, Some(&lyt), "107per").expect("the game starts");
        session.go(&mut scene, &mut area);
        session.frame(&mut scene, &mut area, DT);
        assert!(session.fire(&mut scene, &mut area), "the gun is ready: its fire animation began");
        assert!(!session.fire(&mut scene, &mut area), "the same frame: the gun is cooling");
        session.frame(&mut scene, &mut area, DT);
        assert_eq!(session.world.game.bullets.len(), 1, "the gun's fire0 event made the bolt");
        let bolt = session.world.game.bullets[0];
        let y0 = session.gobs.frame_of(bolt).unwrap().0[1];
        session.frame(&mut scene, &mut area, DT);
        let y1 = session.gobs.frame_of(bolt).unwrap().0[1];
        assert!((y1 - y0 - 100.2 * DT).abs() < 0.05, "flew {} in a frame", y1 - y0);
        for _ in 0..4 {
            session.frame(&mut scene, &mut area, DT);
        }
        assert_eq!(area.damage, [(0x51, 300)], "the hit posted Damage = 300 to the object the area answered");
        assert!(session.world.game.bullets.is_empty(), "the bolt ended on the hit");
        assert!(session.gobs.frame_of(bolt).is_none(), "its Gob is deleted");
    }
}
