//! The creature the player controls, followed by the viewer (plan 3's `sa-control-follows-party`).
//!
//! - [`change`]: what becomes of the two creatures' scene instances (pure, tested)
//! - [`Scene::add_sim_creature`]: a scene instance for a creature the scene does not show (one the
//! simulation made: SwitchPlayerCharacter's new creature), built as the area's load builds a
//! creature's (`area::creature_placed`, `Scene::add_object`)
//! - [`Scene::hide_object`]: a deleted creature's instance leaving the scene
//! - [`Play::take_control`]: --play's driven body, walker, gait and camera on the new creature.
//!
//! This is the interim for the controlled creature only. Objects that scripts make or destroy in
//! general are not followed here: the render client (plan 3's `sa-render-client`) replaces the whole
//! of it, this module included. The binary's glue is `control_follows_party.rs`.

use glam::Vec3;

use crate::area::ObjectKind;
use crate::player::PlayerController;
use crate::resources::Resources;
use crate::scene::Scene;
use crate::window::Play;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// What becomes of the instance of the creature the player stops controlling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Old {
    /// The creature is still in the area (a change of leader): its instance stays in the scene and,
    /// no longer the driven one, is moved by the simulation like any party member.
    Follows(usize),
    /// The creature was deleted (SwitchPlayerCharacter deletes the creature played until then): its
    /// instance leaves the scene. the game's client fades it first; the viewer hides it.
    Leaves(usize),
    /// It had no instance.
    Nothing,
}

/// Where the newly controlled creature's instance comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum New {
    /// The scene already shows it (a party member the scene's creatures were matched to).
    Shown(usize),
    /// None shows it (a creature the simulation made since the area loaded): one is built.
    Build,
}

/// A change of the controlled creature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub from: u32,
    pub to: u32,
    pub old: Old,
    pub new: New,
}

/// The viewer's response when the creature the server's player controls (`controlled`) is not the
/// one it drives (`pc`, scene instance `pc_instance`): `shown` is the instance the scene shows
/// `controlled` with, if any; `old_present` whether `pc` is still a creature of the area,
/// `new_present` whether `controlled` is. None when nothing changes: the same creature, no creature
/// (OBJECT_INVALID), or one the area does not have (the client has no creature to drive).
pub fn change(controlled: u32, pc: u32, pc_instance: Option<usize>, shown: Option<usize>, old_present: bool, new_present: bool) -> Option<Change> {
    if controlled == pc || controlled == INVALID || !new_present {
        return None;
    }
    let old = match pc_instance {
        Some(i) if old_present => Old::Follows(i),
        Some(i) => Old::Leaves(i),
        None => Old::Nothing,
    };
    let new = match shown {
        // The driven instance never is another creature's.
        Some(i) if Some(i) != pc_instance => New::Shown(i),
        _ => New::Build,
    };
    Some(Change { from: pc, to: controlled, old, new })
}

impl Scene {
    /// The scene's own resources (the visual effects', made from the viewer's source at first use). The caller
    /// gives them back with `self.vfx.res = Some(res)` (src/render_client.rs takes them for a frame's handlers).
    pub(crate) fn own_resources(&mut self) -> Result<Resources, String> {
        if let Some(res) = self.vfx.res.take() {
            return Ok(res);
        }
        let s = self.vfx.source.as_ref().ok_or("the scene has no resources to build an instance from")?;
        let mut res = Resources::new(&s.game, s.module.as_deref(), &s.pack).map_err(|e| e.to_string())?;
        if let Some(packs) = &s.anim_packs {
            res.set_anim_packs(packs.clone());
        }
        Ok(res)
    }

    /// Updates a creature instance's equipped right/left hand weapon meshes, anim base weapon class,
    /// and combat audio descriptors from its current equipment (used in `--client match` parity).
    #[allow(clippy::too_many_arguments)]
    pub fn equip_hands(&mut self, instance: usize, id: u32, appearance_row: usize, gender: u8, unarmed_style: bool, right: Option<(u32, u8)>, left: Option<(u32, u8)>, body_base: Option<u32>) {
        if let Some(audio) = self.creature_audio.get_mut(&id) {
            audio.right = right.map(|(b, _)| b);
            audio.left = left.map(|(b, _)| b);
            audio.body = body_base;
        }
        let Ok(mut res) = self.own_resources() else { return };
        let scale = res
            .table("appearance")
            .and_then(|t| t.get(appearance_row, "weaponscale").and_then(|v| v.trim().parse::<f32>().ok()))
            .filter(|&s| s > 0.0)
            .unwrap_or(1.0);
        let model_type = res
            .table("appearance")
            .and_then(|t| t.get(appearance_row, "modeltype").map(str::to_string))
            .unwrap_or_default();
        let r_model = right.and_then(|(b, v)| crate::dress::item_model(&mut res, b, v, gender));
        let l_model = left.and_then(|(b, v)| crate::dress::item_model(&mut res, b, v, gender));
        let baseitems = res.table("baseitems");
        self.set_hand(&mut res, instance, "rhand", r_model.as_deref(), scale);
        self.set_hand(&mut res, instance, "lhand", l_model.as_deref(), scale);
        let set = crate::client_anim::creature_set(&model_type, right.map(|(b, _)| b), left.map(|(b, _)| b), unarmed_style, baseitems.as_deref());
        self.set_client_weapons(instance, set);
        self.vfx.res = Some(res);
    }

    /// A creature's instance built from its tsl-world creature (a creature of the simulation): the
    /// body, head and wielded items of its appearance as the area's load places them
    /// (`area::creature_placed`, `Scene::add_object`), its head tracking, its sounds, its Gob flags.
    /// The body's instance, uploaded at the next draw (Gpu::load_new_items).
    pub fn add_sim_creature(&mut self, c: &tsl_world::Creature) -> Result<usize, String> {
        let mut res = self.own_resources()?;
        let built = (|| {
            let placed = crate::area::creature_placed(&mut res, c)?;
            let first = self.instances.len();
            let body = self.add_object(&mut res, &placed).ok_or_else(|| format!("creature {}: its model {} did not load", placed.template, placed.model))?;
            crate::fragment_view::remember_creature(c);
            if let Some(track) = crate::area::head_track(&mut res, c) {
                self.head_turns.tracks.insert(body, track);
            }
            self.creature_audio.insert(c.object.id.0, crate::area::creature_audio(c));
            // The Gob flags the area's load gives a creature's body and head (GobFlags::new).
            let sight = crate::part_draw::GobSight::creature(c.stats.good_evil, c.stats.race);
            let flags = &mut self.gob_flags;
            flags.sight.resize(self.instances.len(), None);
            flags.hologram.resize(self.instances.len(), false);
            for i in first..self.instances.len() {
                match self.instances[i].placed.kind {
                    ObjectKind::Creature => {
                        flags.sight[i] = Some(sight);
                        flags.hologram[i] = c.hologram != 0;
                    }
                    ObjectKind::Item if c.hologram != 0 => {
                        flags.hologram[i] = true;
                    }
                    _ => {}
                }
            }
            if c.hologram != 0 && flags.holotex.is_none() {
                flags.holotex = res.texture("holotex");
            }
            Ok(body)
        })();
        self.vfx.res = Some(res);
        built
    }

    /// A dynamically spawned simulation placeable (such as a dead Kinrath's lootable body bag)
    /// added to the live `Scene` in `ClientMode::Match`.
    pub fn add_sim_placeable(&mut self, p: &tsl_world::Placeable) -> Result<usize, String> {
        let mut res = self.own_resources()?;
        let built = (|| {
            let placed = crate::area::placeable_placed(&mut res, p)?;
            let inst = self
                .add_object(&mut res, &placed)
                .ok_or_else(|| format!("placeable {}: its model {} did not load", placed.template, placed.model))?;
            self.gob_flags.sight.resize(self.instances.len(), None);
            self.gob_flags.hologram.resize(self.instances.len(), false);
            Ok(inst)
        })();
        self.vfx.res = Some(res);
        built
    }

    /// An object's instance and everything attached to it (the head, the head's gear, the wielded
    /// items) out of the scene: not drawn, no shadow, no emitters. How many instances it hid.
    pub fn hide_object(&mut self, body: usize) -> usize {
        self.hide_instances(body).len()
    }

    /// `hide_object`, giving the instances it hid (those that were not hidden already). What reads
    /// `Instance::hidden` passes them over: the draws (`draw_transforms`, so a saber's blade too), the
    /// shadow casters (shadows.rs), the lights they own (`refresh_lights`: dark), their emitters
    /// (`step_particles`, `particle_batches`), the Gobs' sight test (`step_sight`).
    pub fn hide_instances(&mut self, body: usize) -> Vec<usize> {
        let mut hidden = Vec::new();
        for i in self.object_instances(body) {
            if !self.instances[i].hidden {
                self.instances[i].hidden = true;
                hidden.push(i);
            }
        }
        if self.shadow_focus == Some(body) {
            self.shadow_focus = None;
        }
        hidden
    }

    /// The instances of the object whose body is `body`: the body and every instance attached to it, at any
    /// depth (the head, the head's gear, the wielded items), hidden or not.
    pub fn object_instances(&self, body: usize) -> Vec<usize> {
        (0..self.instances.len())
            .filter(|&i| {
                let mut top = i;
                for _ in 0..64 {
                    match self.instances[top].attach {
                        Some((parent, _)) => top = parent,
                        None => break,
                    }
                }
                top == body
            })
            .collect()
    }

    /// Instances `hide_instances` hid back in the scene (an object the render client faded out and in
    /// again before it left).
    pub fn show_instances(&mut self, instances: &[usize]) {
        for &i in instances {
            if let Some(inst) = self.instances.get_mut(i) {
                inst.hidden = false;
            }
        }
    }

    /// An object that left the client for good (src/render_client.rs: its FadeObject ran out, a door's 'D',
    /// a 3/8): its instances hidden (`hide_instances`; their slots stay, nothing reuses them), and what the
    /// scene keeps beside them for the object let go: its creature sounds (by its id), the head turns of its
    /// instances and those that look at them. The instances hidden.
    pub fn remove_object(&mut self, body: usize, id: Option<u32>) -> Vec<usize> {
        let all = self.object_instances(body);
        let hidden = self.hide_instances(body);
        if let Some(id) = id {
            self.creature_audio.remove(&id);
        }
        let turns = &mut self.head_turns;
        turns.looking.retain(|me, target| !all.contains(me) && !all.contains(target));
        turns.turns.retain(|t| !all.contains(&t.instance) && !all.contains(&t.target));
        self.clear_vfx_for_instances(&all);
        hidden
    }

    /// A door's or placeable's instance for the render client (its 'A' record: src/client_doors.rs `placed`),
    /// built as the area's load builds one (`Scene::add_object`), with the Gob flags `GobFlags::new` gives
    /// it (a door's sight; a placeable none). The body's instance, uploaded at the next draw.
    pub fn add_client_object(&mut self, placed: &crate::area::Placed) -> Result<usize, String> {
        let mut res = self.own_resources()?;
        let first = self.instances.len();
        let body = self.add_object(&mut res, placed);
        self.vfx.res = Some(res);
        let body = body.ok_or_else(|| format!("{} {}: its model {} did not load", if placed.kind == ObjectKind::Door { "door" } else { "placeable" }, placed.template, placed.model))?;
        let flags = &mut self.gob_flags;
        flags.sight.resize(self.instances.len(), None);
        flags.hologram.resize(self.instances.len(), false);
        for i in first..self.instances.len() {
            if self.instances[i].placed.kind == ObjectKind::Door {
                flags.sight[i] = Some(crate::part_draw::GobSight::door());
            }
        }
        Ok(body)
    }
}

impl Play {
    /// --play drives another creature (the client's SetPlayerCreature, ChangeCharacter's
    /// SetCameraFollow and ResetDriveAcceleration): the walker, its radius, height and speeds
    /// from the creature's appearance.2da row (`row`), standing at `position` facing `facing`
    /// (radians from +X) settled on the walkmesh, its scene `instance` the driven one and the one
    /// whose shadow light casts the shadows, the keys' drive reset with the creature's gait, the
    /// follow camera kept (its yaw and place) and its eye height the new creature's. G's route is
    /// dropped. The old creature's instance is the caller's.
    pub fn take_control(&mut self, scene: &mut Scene, instance: Option<usize>, position: Vec3, facing: f32, row: Option<usize>) {
        let appearance = self.motion.appearance.clone();
        let speeds = scene.own_resources().ok().map(|mut res| {
            let speeds = res.table("creaturespeed");
            scene.vfx.res = Some(res);
            speeds
        });
        let mut player = PlayerController::new(position, facing);
        if let (Some(row), Some(appearance), Some(Some(speeds))) = (row, appearance.as_deref(), speeds.as_ref()) {
            player = player.with_appearance(appearance, speeds, row);
        }
        let personal_space = row.and_then(|r| appearance.as_deref()?.get(r, "creperspace")?.trim().parse::<f32>().ok()).unwrap_or(player.radius);
        self.walker = tsl_walkmesh::Walker::new(tsl_walkmesh::NO_OBJECT, player.radius, personal_space, player.height);
        player.settle(&self.world.walking(&self.walker));
        self.player = player;
        self.route = None;
        self.instance = instance;
        // ResetDriveAcceleration and a new gait (the creature's own rates and turns); the other
        // creatures' first places and the simulation's moves stay.
        let (sim_at, moved) = (std::mem::take(&mut self.motion.sim_at), std::mem::take(&mut self.motion.moved));
        self.motion = crate::motion::PlayMotion::new(appearance.clone(), self.motion.camerastyle.clone(), self.motion.style, row);
        self.motion.sim_at = sim_at;
        self.motion.moved = moved;
        if let Some(i) = instance {
            self.motion.moved.remove(&i);
            scene.set_transform(i, self.player.pos, facing - std::f32::consts::FRAC_PI_2);
            scene.instances[i].hidden = false;
        }
        // SetCameraFollow: the stick camera follows the new creature at its eye height (the
        // head height plus the appearance's CameraHeightOffset).
        let eye = crate::follow::eye_height(scene, instance, appearance.as_deref(), row);
        self.follow.eye_height = eye;
        self.follow.stick.eye_height = eye;
        scene.shadow_focus = instance;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PC: u32 = 0x7fff_ffff;
    const T3M4: u32 = 0xd5;

    /// SwitchPlayerCharacter(8) in 001EBO: the player's creature is deleted and T3-M4's made, so
    /// the creature played until then leaves the scene and T3-M4 gets an instance.
    #[test]
    fn a_switch_of_character_replaces_the_deleted_creature() {
        let c = change(T3M4, PC, Some(90), None, false, true).expect("a change");
        assert_eq!(c, Change { from: PC, to: T3M4, old: Old::Leaves(90), new: New::Build });
    }

    /// Tab or a party button (CSWParty::SetLeader): both creatures stay; the new leader's instance
    /// is the one the scene shows it with, the old one is moved by the simulation from now on.
    #[test]
    fn a_change_of_leader_keeps_both_instances() {
        let c = change(0x20, PC, Some(4), Some(7), true, true).expect("a change");
        assert_eq!(c.old, Old::Follows(4));
        assert_eq!(c.new, New::Shown(7));
    }

    /// Nothing to follow: the same creature, OBJECT_INVALID, or a creature the area does not have.
    #[test]
    fn no_change_without_a_new_creature() {
        assert_eq!(change(PC, PC, Some(90), Some(90), true, true), None);
        assert_eq!(change(INVALID, PC, Some(90), None, true, false), None);
        assert_eq!(change(T3M4, PC, Some(90), None, true, false), None);
        // The driven instance is never taken as the new creature's.
        assert_eq!(change(T3M4, PC, Some(90), Some(90), false, true).map(|c| c.new), Some(New::Build));
        // No driven instance yet: nothing to hide.
        assert_eq!(change(T3M4, PC, None, None, false, true).map(|c| c.old), Some(Old::Nothing));
    }

    fn empty_area() -> crate::area::Area {
        crate::area::Area {
            sim: None,
            module: String::new(),
            name: "control follow test".into(),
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

    /// A creature the simulation made (SwitchPlayerCharacter's) gets the instances the area's load gives
    /// the same creature (its body, its head on the headhook), and leaves the scene whole (the head too).
    #[test]
    fn a_creature_of_the_simulation_is_built_as_the_load_builds_it() {
        let Some(game) = crate::steam_install().filter(|g| g.join("chitin.key").is_file()) else { return };
        let pack = crate::resources::DEFAULT_TEXTURE_PACK;
        let mut res = Resources::new(&game, None, pack).unwrap();
        let table = res.table("appearance").unwrap();
        let row = (0..table.rows()).find(|&r| table.get(r, "label").is_some_and(|l| l.eq_ignore_ascii_case("P_MAL_A_MED_01"))).unwrap();
        let mut c = tsl_world::Creature::new(tsl_world::ObjectId(0xd5));
        c.stats.appearance_type = row as u16;
        c.stats.head = 1;
        c.object.set_position([3.0f32, 4.0, 0.0].map(f32::to_bits), false);
        c.object.set_orientation([0.0f32, 1.0, 0.0].map(f32::to_bits));

        let mut loaded_area = empty_area();
        loaded_area.add_creature(&mut res, &c);
        let loaded = Scene::build(&mut res, &loaded_area, 0.0);

        let mut scene = Scene::build(&mut res, &empty_area(), 0.0);
        scene.set_vfx_source(game.clone(), None, pack.to_string());
        let first = scene.instances.len();
        let body = scene.add_sim_creature(&c).unwrap();
        assert_eq!(body, first);
        let built: Vec<(String, Option<usize>)> = scene.instances[first..].iter().map(|i| (i.placed.model.to_ascii_lowercase(), i.attach.map(|a| a.0 - first))).collect();
        let want: Vec<(String, Option<usize>)> = loaded.instances.iter().map(|i| (i.placed.model.to_ascii_lowercase(), i.attach.map(|a| a.0))).collect();
        assert_eq!(built, want, "the body and what hangs on it, as the area's load makes them");
        assert!(built.len() >= 2, "a head on the body: {built:?}");
        assert_eq!(scene.instances[body].placed.position, [3.0, 4.0, 0.0]);
        assert_eq!(scene.instances[body].placed.object, Some(tsl_world::ObjectId(0xd5)));
        assert!(scene.gob_flags.sight[body].is_some(), "a creature's Gob flags");
        assert!(scene.creature_audio.contains_key(&0xd5));

        scene.shadow_focus = Some(body);
        assert_eq!(scene.hide_object(body), built.len());
        assert!(scene.instances[first..].iter().all(|i| i.hidden));
        assert_eq!(scene.shadow_focus, None);
        assert_eq!(scene.hide_object(body), 0, "already out of the scene");

        // The anim base's hide_items(false) (a weapon taken out again after an animation) leaves the items of a body
        // that is out of the scene hidden (the head stands in for a wielded item here: an instance hanging on the body).
        use crate::client_anim::AnimBase;
        let item = first + 1;
        assert_eq!(scene.instances[item].attach.map(|a| a.0), Some(body));
        scene.instances[item].placed.kind = crate::area::ObjectKind::Item;
        crate::scene::SceneBase { scene: &mut scene, instance: body, set: Default::default() }.hide_items(false);
        assert!(scene.instances[item].hidden, "an item of a hidden body shown");
        scene.show_instances(&[body]);
        crate::scene::SceneBase { scene: &mut scene, instance: body, set: Default::default() }.hide_items(false);
        assert!(!scene.instances[item].hidden, "the body back: its items shown");
    }
}
