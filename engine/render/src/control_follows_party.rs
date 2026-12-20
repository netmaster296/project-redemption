//! redemption drives whichever creature the simulation's player controls (plan 3's
//! `sa-control-follows-party`; tsl-render's control_follow.rs has the pieces and the game's account).
//!
//! Each frame `PlaySim::follow_control` compares the creature the simulation's player controls
//! (`Party::controlled_creature`: CSWSPlayer::SetGameObject, which SwitchPlayerCharacter, SetPartyLeader and
//! the client's ChangeCharacter set) with the one the viewer drives (`PlaySim::pc`). When they differ the
//! viewer follows: the new creature's scene instance (the one the scene shows it with, else one built from
//! the simulation's creature), the deleted creature's instance out of the scene or the old leader's left to
//! the simulation, then `PlaySim::pc` / `pc_instance`, --play's walker, gait and camera, the combat effects'
//! player. Everything that reads `PlaySim::pc` (the HUD, the menus, the input, the sounds' owner, the walk's
//! sync) follows from there. One `ui: control:` line per decision, with its inputs.
//!
//! The interim for the controlled creature only: objects scripts make or destroy in general are not
//! followed (gap_log.rs logs them); the render client replaces all of it.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use glam::Vec3;
use tsl_render::control_follow::{self as cf, New, Old};
use tsl_render::scene::Scene;
use tsl_render::window::Play;

use crate::playsim::PlaySim;

thread_local! {
    /// Lines said once (a creature the viewer cannot follow, what the simulation does not model).
    static SAID: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// The tags of the creatures the viewer took control of (a deleted one is named by it).
    static TAGS: RefCell<HashMap<u32, String>> = RefCell::new(HashMap::new());
}

/// `line` the first time it is asked for, else nothing.
pub fn once(line: String) -> Option<String> {
    SAID.with(|s| s.borrow_mut().insert(line.clone()).then_some(line))
}

impl PlaySim {
    /// Visual body signature for a creature: `(appearance_type, slot_body(id, body_var, tex_var), slot_head(id))`.
    pub(crate) fn creature_look_sig(&self, id: u32) -> Option<(u16, Option<(u32, u8, u8)>, Option<u32>)> {
        let c = self.runner.creature_of(id)?;
        let body = c.data.equipment.iter().find(|(m, _)| *m == 0x02).map(|(_, i)| (i.object.id.0, i.body_variation, i.texture_variation));
        let head = c.data.equipment.iter().find(|(m, _)| *m == 0x01).map(|(_, i)| i.object.id.0);
        Some((c.data.stats.appearance_type, body, head))
    }

    /// The viewer drives the creature the simulation's player controls (module comment). Called by
    /// PlayUi::frame before --play's position is given to the simulation and again after the
    /// simulation's frame; the log lines.
    pub fn follow_control(&mut self, scene: &mut Scene, mut play: Option<&mut Play>) -> Vec<String> {
        if self.client.is_some() {
            return self.follow_polled(scene, play);
        }
        // The driven creature's body is drawn from its appearance and worn armor/clothing/headgear:
        // after a module change and whenever appearance, SLOT_BODY (0x02), or SLOT_HEAD (0x01) changes.
        let looks = self.creature_look_sig(self.pc);
        let changed = match (self.pc_look, looks) {
            (Some((id, s_app, s_body, s_head)), Some((app, body, head))) if id == self.pc && (s_app != app || s_body != body || s_head != head) => {
                Some(if s_app != app {
                    format!("its appearance changed from {s_app} to {app}")
                } else {
                    format!("its worn armor/clothing or headgear changed (body {s_body:?} -> {body:?}, head {s_head:?} -> {head:?})")
                })
            }
            _ => None,
        };
        let why = if std::mem::take(&mut self.player_redraw) { Some("the module change".to_string()) } else { changed };
        let mut lines = match why {
            Some(why) => self.redraw_player(&why, scene, play.as_deref_mut()),
            None => Vec::new(),
        };
        lines.extend(self.note_other_looks());
        lines.extend(self.follow_polled(scene, play));
        lines
    }

    /// The other creatures the scene draws (the party's members, the area's own): one that has another appearance than it
    /// had keeps the body the scene built
    /// under `match`; the render client (`--client messages`) draws it again. Said once for each, with both rows.
    fn note_other_looks(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        let ids: Vec<u32> = self.instances.keys().copied().filter(|&id| id != self.pc).collect();
        for id in ids {
            let Some(now) = self.runner.creature_of(id).map(|c| c.data.stats.appearance_type) else { continue };
            let before = *self.looks_seen.entry(id).or_insert(now);
            if before != now {
                self.looks_seen.insert(id, now);
                let tag = tsl_sim::dialogue::tag_of(&self.runner, id).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
                lines.extend(once(format!(
                    "ui: control: not modelled under match: {id:#x} \"{tag}\" has appearance {now} (was {before}); its scene instance keeps the body the scene was built with ({:?}); --client messages draws it again",
                    self.instances.get(&id)
                )));
            }
        }
        lines
    }

    /// After a module change (`--client match`) the player's body is drawn from the creature the simulation holds as
    /// the player: its appearance row's model, head and wielded items (`Scene::add_sim_creature`, as the area's load
    /// builds a creature's), not the scene's own body for the player, which main.rs `travel_to` makes from the
    /// traveller the session started with (the new game's character: a human in 002EBO while the player plays T3-M4).
    /// the game's client dresses every creature, the player's too, from the appearance record the server sends with the
    /// creature's 'A' at every area load (HandleServerToPlayerCreatureUpdate_Appearance, the rebuild :
    /// client_appearance.rs), and again when it changes. The scene's own body is hidden; --play drives the new one from
    /// where the viewer's arrival stood. One `ui: control:` line with the inputs.
    fn redraw_player(&mut self, why: &str, scene: &mut Scene, play: Option<&mut Play>) -> Vec<String> {
        let controlled = self.runner.server.party.controlled_creature();
        if controlled != self.pc {
            // The polling's change of control builds it (`follow_polled`).
            return Vec::new();
        }
        let Some(data) = self.runner.creature_of(controlled).map(|c| c.data.clone()) else {
            return once(format!("ui: control: {why}: the player {controlled:#x} is no creature of the area: the scene's own body stays (scene instance {:?})", self.pc_instance)).into_iter().collect();
        };
        let tag = tsl_sim::dialogue::tag_of(&self.runner, controlled).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
        TAGS.with(|t| t.borrow_mut().insert(controlled, tag.clone()));
        let row = data.stats.appearance_type as usize;
        let was = self.pc_instance.and_then(|i| scene.instances.get(i)).map(|i| i.placed.model.clone());
        let sig = self.creature_look_sig(controlled).unwrap_or((row as u16, None, None));
        let built = match scene.add_sim_creature(&data) {
            Ok(i) => i,
            Err(e) => {
                self.pc_look = Some((controlled, sig.0, sig.1, sig.2));
                return vec![format!("ui: control: {why}: no scene instance for the player {controlled:#x} \"{tag}\" (appearance {row}): {e}; the scene's own body (instance {:?}, model {was:?}) stays", self.pc_instance)];
            }
        };
        let mut lines = vec![format!(
            "ui: control: {why}: the player {controlled:#x} \"{tag}\" is drawn from the simulation's creature: scene instance {built} (appearance {row}, model {}), not the scene's body drawn before (instance {:?}, model {})",
            scene.instances[built].placed.model,
            self.pc_instance,
            was.as_deref().unwrap_or("none")
        )];
        if let Some(old) = self.pc_instance.filter(|&old| old != built) {
            let n = scene.hide_object(old);
            lines.push(format!("ui: control: the body drawn before, instance {old}, leaves the scene ({n} instances hidden at once)"));
        }
        self.pc_instance = Some(built);
        self.pc_look = Some((controlled, sig.0, sig.1, sig.2));
        // The new body's animation requests start again from the server's (playsim.rs `frame`).
        self.shown.remove(&controlled);
        self.requested.remove(&controlled);
        scene.combat_fx.player = controlled;
        if let Some(p) = play {
            let (position, facing) = (p.player.pos, p.player.facing);
            p.take_control(scene, Some(built), position, facing, Some(row));
            lines.push(format!(
                "ui: control: --play drives {controlled:#x} \"{tag}\" at {:.3},{:.3},{:.3} (radius {:.2}, walk {:.2} m/s, run {:.2} m/s, eye height {:.2})",
                p.player.pos.x, p.player.pos.y, p.player.pos.z, p.player.radius, p.player.walk_speed, p.player.run_speed, p.follow.eye_height
            ));
        }
        lines
    }

    /// The polling half of `follow_control`: the creature the simulation's player controls against the one driven.
    fn follow_polled(&mut self, scene: &mut Scene, play: Option<&mut Play>) -> Vec<String> {
        if self.client.is_some() {
            // `--client messages`: the server's 5/2 says when control changes ( writes it after the
            // player's 5/1, so the creature's 'A' has come first); the polling, New::Build and Old::Leaves are off
            // (`take_client_control`). Tab, the party buttons and V still write the server's party leader.
            return once("ui: control: under --client messages the viewer follows the client's 5/2, not the party's polling (no instance is built here, none hidden)".to_string()).into_iter().collect();
        }
        let controlled = self.runner.server.party.controlled_creature();
        if controlled == self.pc {
            return Vec::new();
        }
        let new_present = self.runner.creature_of(controlled).is_some();
        let old_present = self.runner.creature_of(self.pc).is_some();
        let shown = self.instances.get(&controlled).copied();
        let Some(change) = cf::change(controlled, self.pc, self.pc_instance, shown, old_present, new_present) else {
            return once(format!(
                "ui: control: the simulation's player controls {controlled:#x}, which the area has no creature for; the viewer keeps driving {:#x} (scene instance {:?})",
                self.pc, self.pc_instance
            ))
            .into_iter()
            .collect();
        };
        let mut lines = Vec::new();
        let Some(data) = self.runner.creature_of(controlled).map(|c| c.data.clone()) else { return lines };
        let tag = |r: &tsl_sim::script::Runner, id: u32| tsl_sim::dialogue::tag_of(r, id).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
        let to_tag = tag(&self.runner, controlled);
        // A creature the simulation deleted has no tag to ask for any more: the one it had when the viewer took it.
        let from_tag = tsl_sim::dialogue::tag_of(&self.runner, change.from)
            .map(|t| String::from_utf8_lossy(&t).into_owned())
            .or_else(|| TAGS.with(|t| t.borrow().get(&change.from).cloned()))
            .unwrap_or_default();
        TAGS.with(|t| t.borrow_mut().insert(controlled, to_tag.clone()));
        let position = Vec3::from(data.object.position());
        let o = data.object.orientation();
        let facing = if o[0] == 0.0 && o[1] == 0.0 { play.as_ref().map_or(0.0, |p| p.player.facing) } else { o[1].atan2(o[0]) };
        let row = data.stats.appearance_type as usize;
        let instance = match change.new {
            New::Shown(i) => {
                self.instances.remove(&controlled);
                lines.push(format!("ui: control: {controlled:#x} \"{to_tag}\" is shown by scene instance {i}, which the viewer drives from now on"));
                Some(i)
            }
            New::Build => match scene.add_sim_creature(&data) {
                Ok(i) => {
                    lines.push(format!(
                        "ui: control: scene instance {i} built for {controlled:#x} \"{to_tag}\" from the simulation's creature (appearance {row}, model {}, at {:.3},{:.3},{:.3} facing {:.1} degrees)",
                        scene.instances[i].placed.model,
                        position.x,
                        position.y,
                        position.z,
                        facing.to_degrees()
                    ));
                    Some(i)
                }
                Err(e) => {
                    lines.push(format!("ui: control: no scene instance for {controlled:#x} \"{to_tag}\": {e}; the viewer drives it unseen"));
                    None
                }
            },
        };
        match change.old {
            Old::Follows(i) => {
                self.instances.insert(change.from, i);
                lines.push(format!("ui: control: {:#x} \"{from_tag}\" is still in the area: its scene instance {i} is moved by the simulation from now on", change.from));
                if let Some(l) = once("ui: control: not modelled: the followers' walk (the server's quick walk and the client party's follow movement are off in redemption): a former leader stands where the simulation leaves it".to_string()) {
                    lines.push(l);
                }
            }
            Old::Leaves(i) => {
                let n = scene.hide_object(i);
                lines.push(format!(
                    "ui: control: {:#x} \"{from_tag}\" was deleted by the simulation: its scene instance {i} leaves the scene",
                    change.from
                ));
            }
            Old::Nothing => lines.push(format!("ui: control: {:#x} had no scene instance", change.from)),
        }
        // The new creature's animation requests start again from the server's (playsim.rs `frame`).
        self.shown.remove(&controlled);
        self.requested.remove(&controlled);
        self.pc = controlled;
        self.pc_instance = instance;
        self.pc_look = self.creature_look_sig(controlled).map(|(app, body, head)| (controlled, app, body, head));
        scene.combat_fx.player = controlled;
        if let Some(p) = play {
            p.take_control(scene, instance, position, facing, Some(row));
            lines.push(format!(
                "ui: control: --play drives {controlled:#x} \"{to_tag}\" at {:.3},{:.3},{:.3} (radius {:.2}, walk {:.2} m/s, run {:.2} m/s, eye height {:.2})",
                p.player.pos.x, p.player.pos.y, p.player.pos.z, p.player.radius, p.player.walk_speed, p.player.run_speed, p.follow.eye_height
            ));
        }
        lines.push(format!("ui: control: the viewer now drives {controlled:#x} \"{to_tag}\" (scene instance {instance:?}), was {:#x} \"{from_tag}\"", change.from));
        lines
    }

    /// `--client messages`: a 5/2 the client applied, handed to
    /// the viewer. The creature's instance is the one its 'A' made (the RenderClient's); --play drives it from where
    /// the client holds it, with the walker
    /// gait and eye height of its appearance row (read through `ServerPeek`: wave 1 dresses the server's creature)
    /// as `follow_control` does under `match`, but nothing is built and nothing hidden here: the instances come by
    /// 'A' and leave by 'D'. The creature driven until now is moved by the mirror like any creature of the client's
    /// table from here on. OBJECT_INVALID (the unload's 5/2) leaves --play where it is. One `ui: control:` line per
    /// decision, with its inputs.
    pub(crate) fn take_client_control(&mut self, c: &tsl_render::render_client::Control, scene: &mut Scene, play: Option<&mut Play>) -> Vec<String> {
        let mut lines = Vec::new();
        let tag = |r: &tsl_sim::script::Runner, id: u32| tsl_sim::dialogue::tag_of(r, id).map(|t| String::from_utf8_lossy(&t).into_owned());
        if c.id == cf::INVALID {
            lines.push(format!(
                "ui: control: the client's 5/2 gave OBJECT_INVALID (the module unloads; handler answered {}): --play keeps its walker, the viewer's creature {:#x} has no instance until the next 5/2",
                u8::from(c.applied),
                self.pc
            ));
            // Viewer choice: keep `pc`/`pc_tag` through the unload's INVALID 5/2 so the next 5/2's `was` can name the
            // creature driven in the module left behind. the game's own client does not keep it: UnloadModule
            // clears the player creature with SetPlayerCreature(0x7f000000). Only the scene instance is dropped here.
            self.pc_instance = None;
            return lines;
        }
        let from = self.pc;
        // The tag `pc` had when control last moved to it (recorded in `pc_tag`), preferred over a look-up: across a
        // module change the new module's creature list can hold `from`'s id for a different creature (ids repeat per
        // module, UnloadModule renews the object array), and TAGS only remembers ids that already took control. The
        // server has the record this mirrors on its side: the per-player client-update writer keeps the
        // last id it sent and sends the old creature's INVALID 5/2 before the new one's. On the client side
        // there is no such record to read: the engine clears its player creature in UnloadModule, so `pc_tag`
        // is what carries the tag over the change.
        let from_tag = self.pc_tag.clone().unwrap_or_else(|| tag(&self.runner, from).or_else(|| TAGS.with(|t| t.borrow().get(&from).cloned())).unwrap_or_default());
        let to_tag = tag(&self.runner, c.id).unwrap_or_default();
        TAGS.with(|t| t.borrow_mut().insert(c.id, to_tag.clone()));
        let held = self.client.as_ref().and_then(|s| s.rc.objects.get(&c.id)).map(|o| (o.block.position, o.block.orientation));
        let Some((at, o)) = held else {
            lines.push(format!("ui: control: the client's 5/2 names {:#x} \"{to_tag}\", which the client does not hold: the viewer keeps driving {from:#x}", c.id));
            return lines;
        };
        // The client holds the position of the creature's 'A' record (the creature 'U' that moves it is wave 3's: the
        // mirror drives the instance from the server), so a creature that has moved since its 'A' (a companion walked as
        // the leader, a follower sent away) is taken over where the server has it, as `follow_control` does under
        // `match`; the 'A' record's is the fallback. Taking the 'A' position put a character Tab-ed back to where it
        // stood at the load, and --play wrote that into the server's creature.
        let (at, o) = self.runner.creature_of(c.id).map_or((at, o), |cr| (cr.data.object.position(), cr.data.object.orientation()));
        let position = Vec3::from(at);
        let facing = if o[0] == 0.0 && o[1] == 0.0 { play.as_ref().map_or(0.0, |p| p.player.facing) } else { o[1].atan2(o[0]) };
        let peek = tsl_render::server_peek::RunnerPeek::new(&self.runner);
        let row = tsl_render::server_peek::ServerPeek::creature_to_dress(&peek, c.id).map(|d| d.stats.appearance_type as usize);
        if from != c.id {
            match self.client.as_ref().and_then(|s| s.rc.instance_of(from)) {
                Some(i) => lines.push(format!("ui: control: {from:#x} \"{from_tag}\" is still drawn by the client (instance {i}): the simulation moves it from now on")),
                None => lines.push(format!("ui: control: {from:#x} \"{from_tag}\" has no instance of the client's")),
            }
        }
        // The new creature's animation requests start again from the server's (playsim.rs `frame`).
        self.shown.remove(&c.id);
        self.requested.remove(&c.id);
        self.pc = c.id;
        self.pc_tag = Some(to_tag.clone());
        self.pc_instance = c.instance;
        self.instances.remove(&c.id);
        scene.combat_fx.player = c.id;
        if let Some(p) = play {
            p.take_control(scene, c.instance, position, facing, row);
            lines.push(format!(
                "ui: control: --play drives {:#x} \"{to_tag}\" at {:.3},{:.3},{:.3} (radius {:.2}, walk {:.2} m/s, run {:.2} m/s, eye height {:.2}; appearance {row:?})",
                c.id, p.player.pos.x, p.player.pos.y, p.player.pos.z, p.player.radius, p.player.walk_speed, p.player.run_speed, p.follow.eye_height
            ));
        }
        lines.push(format!(
            "ui: control: the viewer now drives {:#x} \"{to_tag}\" (scene instance {:?}), was {from:#x} \"{from_tag}\" (the client's 5/2; camera follows: {}, handler answered {})",
            c.id,
            c.instance,
            c.camera_follow,
            u8::from(c.applied)
        ));
        lines
    }
}
