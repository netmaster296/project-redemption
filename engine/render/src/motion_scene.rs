//! The scene's client creatures as creature_motion.rs's standalone functions read and drive them
//! (`SceneMotion`: the Facing, Positioning and Striding traits over a creature's ClientCreature
//! its anim base in the scene and the frame's inputs). redemption Scene uses it for the facing of
//! the creatures the server moves (RotateCreatureToOrientation), the driven player's walk, run
//! and pause and the followers' (FollowAnimationUpdate).
//!
//! What the standalone answers where the engine asks its world: a conversation's animations
//! (CSWCObject::AnimationDialog) are the scene's DialogAnimTables' (Scene::dialog_anim), the drive
//! is blocked only by them (no pending server actions for the keys' drive, no engaged state), no stealth and no feats, the anim base's lean is not
//! modelled, the camera mode is 5 only for the creature `ServerView::camera_leader` marks. The
//! server creature is `anim.server` with `facing_view` (playsim.rs fills both from tsl-sim); a
//! creature without one modelled (`anim.server` None) answers as a live, calm server creature
//! so that it still turns.

use crate::client_anim::{AnimBase, AnimTable, ClientCreature, FireForget};
use crate::creature_motion::{Distance, Facing, INVALID, Positioning, ServerCreature, Striding};
use crate::motion::Gait;
use crate::scene::SceneBase;
use tsl_world::object::normalize;

pub struct SceneMotion<'a, 'b> {
    pub c: &'a mut ClientCreature,
    pub base: &'a mut SceneBase<'b>,
    pub table: &'a AnimTable,
    /// : the frame's milliseconds.
    pub frame_ms: u32,
    pub gait: Gait,
    pub forward: f32,
    pub lateral: f32,
    /// The party's follow record for the creature, its
    /// place in the party and its run speed.
    pub follow: (f32, [f32; 3]),
    pub party_index: i32,
    pub run_speed: f32,
    /// What the hostile facing turned the server creature to (the engine writes the server creature
    /// the caller may hand it to the simulation).
    pub server_turned: Option<[f32; 3]>,
}

impl<'a, 'b> SceneMotion<'a, 'b> {
    pub fn new(c: &'a mut ClientCreature, base: &'a mut SceneBase<'b>, table: &'a AnimTable, frame_ms: u32, gait: Gait) -> SceneMotion<'a, 'b> {
        SceneMotion { c, base, table, frame_ms, gait, forward: 0.0, lateral: 0.0, follow: (0.0, [0.0, 1.0, 0.0]), party_index: -1, run_speed: gait.run_dist * 1000.0, server_turned: None }
    }

    /// The facing as the scene shows it (radians counterclockwise from +X), from.
    pub fn facing_angle(&self) -> f32 {
        let [x, y, _] = self.facing();
        y.atan2(x)
    }
}

impl Facing for SceneMotion<'_, '_> {
    fn server(&mut self) -> Option<ServerCreature> {
        let v = self.c.facing_view;
        let s = self.c.anim.server.unwrap_or_default();
        Some(ServerCreature {
            debilitated: v.debilitated,
            dead: s.dead,
            party_member: s.party_member,
            hit_points: if self.c.anim.server.is_some() { s.hit_points } else { 1 },
            in_combat: v.in_combat,
            attack_target: v.attack_target.0,
            spell_target: v.spell_target.0,
            orientation: v.orientation,
            flags_1114: 2,
        })
    }
    fn has_move_action(&mut self) -> bool {
        self.c.facing_view.move_action
    }
    fn reputation(&mut self, target: u32) -> i32 {
        let v = self.c.facing_view;
        let hostile = (target == v.attack_target.0 && v.attack_target.1) || (target == v.spell_target.0 && v.spell_target.1);
        if target != INVALID && hostile { 0 } else { 50 }
    }
    fn server_set_orientation(&mut self, v: [f32; 3]) {
        self.server_turned = Some(v);
    }
    fn facing(&self) -> [f32; 3] {
        self.c.facing.unwrap_or_else(|| self.c.mover.map_or([0.0, 1.0, 0.0], |m| [m.facing.x, m.facing.y, 0.0]))
    }
    fn frame_ms(&self) -> u32 {
        self.frame_ms
    }
    fn current(&self) -> u16 {
        self.c.anim.current
    }
    fn humanoid_byte(&self) -> Option<u8> {
        Some(if self.c.anim.set.humanoid { 1 } else { 2 })
    }
    fn abort_fire_forget(&mut self) {
        self.c.anim.abort_fire_forget(false, self.base, self.table);
    }
    fn add_fire_forget(&mut self, id: u16) {
        self.c.anim.add_fire_forget(id, FireForget::Plain, self.base, self.table);
    }
    fn set_orientation(&mut self, v: [f32; 3]) {
        let n = normalize(v);
        self.c.facing = Some(n);
        if let Some(m) = self.c.mover.as_mut() {
            m.facing = glam::Vec2::new(n[0], n[1]);
        }
    }
}

impl Positioning for SceneMotion<'_, '_> {
    fn position(&self) -> [f32; 3] {
        [0.0; 3]
    }
    fn server_position(&self) -> [f32; 3] {
        [0.0; 3]
    }
    fn set_server_position(&mut self, _p: [f32; 3]) {}
    fn slide_left(&self) -> u32 {
        0
    }
    fn set_slide_left(&mut self, _ms: u32) {}
    fn set_position(&mut self, _p: [f32; 3]) {}
    fn set_ground_normal(&mut self, _v: [f32; 3]) {}
    fn path(&self) -> Option<Vec<[f32; 3]>> {
        None
    }
    fn path_flag(&self) -> u32 {
        0
    }
    fn path_share(&self) -> f32 {
        1.0
    }
    fn set_path_share(&mut self, _share: f32) {}
    fn stationary(&self, id: u16) -> bool {
        self.table.stationary(id, &self.c.anim.set)
    }
    fn walking(&self, id: u16) -> bool {
        self.table.walking(id, &self.c.anim.set)
    }
    fn running(&self, id: u16) -> bool {
        self.table.running(id, &self.c.anim.set)
    }
    fn walk_speed(&self) -> f32 {
        self.gait.walk_dist * 1000.0
    }
    fn run_speed(&self) -> f32 {
        self.run_speed
    }
    fn distance(&self, which: Distance) -> f32 {
        match which {
            Distance::Walk => self.gait.walk_dist,
            Distance::Run => self.gait.run_dist,
        }
    }
    fn walk_only(&self) -> u32 {
        u32::from(self.c.anim.set.walk_only)
    }
    fn set_walk_only(&mut self, on: u32) {
        self.c.anim.set.walk_only = on != 0;
        self.base.set.walk_only = on != 0;
    }
    fn slowed(&self) -> u16 {
        self.c.anim.walk_alt
    }
    fn animation_length(&self, id: u16) -> f32 {
        self.base.length_ms(id)
    }
    fn base_length(&self, id: u16) -> f32 {
        self.base.length_ms(id)
    }
    fn base_time(&self, id: u16) -> f32 {
        self.base.time_ms(id)
    }
    fn base_set_animation(&mut self, id: u16, speed: f32, flags: u32, start: f32) {
        crate::client_anim::Animator::base_play(self.base, id, speed, flags, start);
    }
    fn moving_facing(&self) -> [f32; 3] {
        self.facing()
    }
    fn standing_facing(&self) -> [f32; 3] {
        self.facing()
    }
    fn set_moving_facing(&mut self, _v: [f32; 3]) {}
    fn set_standing_facing(&mut self, _v: [f32; 3]) {}
}

impl Striding for SceneMotion<'_, '_> {
    /// CSWCObject::AnimationDialog: IsFireForgetDialogAnimation, else
    /// IsLoopingDialogAnimation, over the scene's tables. The number alone decides it
    /// a conversation up or not: a creature left lying in a conversation's loop (cut013L, 1412)
    /// stays down until something asks it another animation.
    fn dialog_animation(&self, id: u16) -> bool {
        let t = &self.base.scene.dialog_anim;
        t.is_fire_and_forget(id) || t.is_looping(id)
    }
    fn server_app(&self) -> bool {
        self.c.anim.server.is_some()
    }
    /// IsDriveAnimationBlocked: blocks drive_animation from overwriting active combat
    /// swings / dodge reactions or dialog animations while standing (R2-28). Note: general combat
    /// mode is NOT melee engagement; passing `combat` here would
    /// block returning from WALK/RUN to PAUSE/READY when stopping in combat mode.
    fn drive_blocked(&mut self) -> bool {
        if self.c.anim.server.is_some_and(|s| s.debilitated) {
            return true;
        }
        let cur = self.c.anim.current;
        let dialog = self.dialog_animation(cur);
        // Never block transitioning out of WALK/RUN (stationary==false, looping==false, fireforget==false).
        if !self.table.stationary(cur, &self.c.anim.set) {
            return crate::creature_motion::drive_animation_blocked(0, false, dialog) != 0;
        }
        let non_idle = !matches!(
            cur,
            crate::client_anim::ids::PAUSE
                | crate::client_anim::ids::READY
                | crate::client_anim::ids::PAUSE_INJURED
        );
        let action_anim = non_idle && self.c.anim.server.is_some_and(|s| s.actions_pending);
        let pending = !self.c.anim.queue.is_empty()
            || (self.c.anim.remaining > 0 && self.table.fire_and_forget(cur, &self.c.anim.set));
        if self.forward.abs() < 1e-4 && (pending || action_anim) {
            return true;
        }
        crate::creature_motion::drive_animation_blocked(0, pending, dialog) != 0
    }
    fn base_set_lean(&mut self, _lean: f32) {}
    fn appearance_speeds(&self) -> [f32; 3] {
        [self.gait.drive_max, self.gait.drive_walk, self.gait.drive_run]
    }
    fn stealth_flags(&self) -> u16 {
        u16::from(self.c.stealth)
    }
    fn has_feat(&self, feat: u16) -> bool {
        feat == 0xc5 && self.c.stealth_run
    }
    fn forward_speed(&self) -> f32 {
        self.forward
    }
    fn set_forward_speed(&mut self, speed: f32) {
        self.forward = speed;
    }
    fn lateral_speed(&self) -> f32 {
        self.lateral
    }
    fn set_speed(&mut self, speed: f32) {
        self.c.anim.speed = speed;
    }
    fn picked(&self) -> u32 {
        self.c.picked
    }
    fn set_picked(&mut self, id: u32) {
        self.c.picked = id;
    }
    fn set_running(&mut self, running: u8) {
        self.c.running = running;
    }
    fn set_animation(&mut self, id: u16, keep: u32, _flag: u32) {
        self.c.anim.set_animation(id, keep != 0, self.base, self.table);
    }
    fn in_party(&self) -> u32 {
        u32::from(self.c.anim.server.is_some_and(|s| s.party_member))
    }
    fn creature_injured(&mut self) -> bool {
        self.c.anim.server.is_some_and(|s| s.injured)
    }
    fn app_injured(&mut self) -> bool {
        self.c.anim.server.is_some_and(|s| s.injured)
    }
    fn camera_mode(&self) -> u8 {
        if self.c.anim.server.is_some_and(|s| s.camera_leader) { 5 } else { 0 }
    }
    fn party_leader(&mut self) -> bool {
        self.c.anim.server.is_some_and(|s| s.camera_leader)
    }
    fn combat_mode(&self) -> u32 {
        u32::from(self.c.anim.combat)
    }
    fn pause_animation(&self, id: u16) -> bool {
        self.table.pause(id, &self.c.anim.set)
    }
    fn party_index(&mut self) -> i32 {
        self.party_index
    }
    fn follow_record(&mut self, _index: i32) -> (f32, [f32; 3]) {
        self.follow
    }
    fn dialog_up(&self) -> bool {
        self.c.anim.dialog_state
    }
}

#[cfg(test)]
mod tests {
    use crate::area::{Area, ObjectKind};
    use crate::client_anim::{AnimBase, ids};
    use crate::ingame_dialog::InGameDialog;
    use crate::ingame_dialog_scene::SceneObjects;
    use crate::motion::Gait;
    use crate::resources::{DEFAULT_TEXTURE_PACK, Resources};
    use crate::scene::Scene;
    use glam::Vec3;

    /// The participant's client id the tests hand SetDialogAnimations (the player's, 101Awake's "PLAYER").
    const PLAYER: u32 = 0x7fff_ffff;

    fn scene(module: &str) -> Option<Scene> {
        let root = crate::steam_install().filter(|g| g.join("chitin.key").is_file())?;
        let mut res = Resources::new(&root, Some(module), DEFAULT_TEXTURE_PACK).ok()?;
        let area = Area::load(&mut res, module, true).ok()?;
        Some(Scene::build(&mut res, &area, 0.0))
    }

    fn current(scene: &mut Scene, i: usize) -> u16 {
        scene.with_client(i, |c, _, _| c.anim.current).unwrap()
    }

    /// A humanoid client creature of the scene and a looping cutscene animation (the "l" group, 1400..=1527)
    /// its model has.
    fn lying(scene: &mut Scene) -> (usize, u16) {
        let creatures: Vec<usize> = (0..scene.instances.len())
            .filter(|&i| scene.instances[i].placed.kind == ObjectKind::Creature && scene.instances[i].client.as_ref().is_some_and(|c| c.anim.set.humanoid))
            .collect();
        let (i, a) = creatures
            .into_iter()
            .find_map(|i| (0x578..=0x5f7u16).find(|&a| scene.with_client(i, |_, b, _| b.has(a)) == Some(true)).map(|a| (i, a)))
            .expect("a humanoid with a looping cutscene animation");
        // Its server creature, live.
        let view = crate::client_anim::ServerView { dead: false, party_member: true, hit_points: 20, injured: false, camera_leader: true, actions_pending: false, debilitated: false };
        scene.client_server(i, Some(view));
        (i, a)
    }

    #[test]
    fn the_wake_up_numbers_are_conversation_animations() {
        let Some(scene) = scene("101per") else { return };
        let t = &scene.dialog_anim;
        let dialog = |id: u16| t.is_fire_and_forget(id) || t.is_looping(id);
        for id in [1409, 1410, 1412] {
            assert!(t.is_looping(id) && !t.is_fire_and_forget(id) && dialog(id), "{id}");
        }
        for id in [1011, 1013] {
            assert!(t.is_fire_and_forget(id) && !t.is_looping(id) && dialog(id), "{id}");
        }
        assert!(t.is_looping(0x272e) && t.is_overlay(0x272e) && dialog(0x272e));
        assert!(!dialog(ids::PAUSE) && !dialog(ids::WALK) && !dialog(ids::RUN));
        let animations = scene.animations.clone().unwrap();
        let set = crate::client_anim::AnimSet::default();
        let name = |id: u16| crate::client_anim::animation_name(&animations, id, &set).unwrap();
        assert_eq!([name(1409), name(1410), name(1011), name(1412), name(1013)], ["cut010l", "cut011l", "cut012", "cut013l", "cut014"]);
    }

    /// The keys' drive for one frame as the client runs it: `drive_pick` leaves the pick, the client's frame
    /// (AIUpdate) runs on it.
    fn driven(scene: &mut Scene, instance: usize, forward: f32, gait: &Gait) -> bool {
        let picked = scene.drive_pick(instance, forward, gait, 1.0 / 30.0);
        scene.client_frame(1.0 / 30.0);
        picked
    }

    #[test]
    fn a_conversations_animation_holds_against_the_drive_until_the_reset() {
        let Some(mut scene) = scene("101per") else { return };
        let (i, looping) = lying(&mut scene);
        let gait = Gait::default();
        let tables = scene.dialog_anim.clone();
        let instance_of = move |id: u32| (id == PLAYER).then_some(i);
        let node = |scene: &mut Scene, gui: &mut InGameDialog, list: &[(u32, u16)]| {
            gui.alloc_anim_now(list.len());
            for (slot, &(id, a)) in list.iter().enumerate() {
                gui.set_anim_now(slot, id, a);
            }
            let mut objects = SceneObjects { scene, instance_of: &instance_of, party: [None; 3], placeables: None };
            gui.set_dialog_animations(&mut objects, &tables);
        };
        for close in [false, true] {
            let mut gui = InGameDialog::default();
            node(&mut scene, &mut gui, &[(PLAYER, looping)]);
            assert_eq!(current(&mut scene, i), looping);
            for _ in 0..30 {
                assert!(driven(&mut scene, i, 0.0, &gait));
            }
            assert_eq!(current(&mut scene, i), looping, "the drive leaves the conversation's loop");
            if close {
                gui.alloc_anim_now(0);
                let mut objects = SceneObjects { scene: &mut scene, instance_of: &instance_of, party: [None; 3], placeables: None };
                gui.close_dialog(&mut objects, |_, _, _| {});
            } else {
                node(&mut scene, &mut gui, &[]);
            }
            assert_eq!(current(&mut scene, i), ids::PAUSE, "put back (close {close})");
            driven(&mut scene, i, 2.0, &gait);
            assert_eq!(current(&mut scene, i), ids::WALK, "the drive's again (close {close})");
            driven(&mut scene, i, 0.0, &gait);
            assert_eq!(current(&mut scene, i), ids::PAUSE);
        }
    }

    #[test]
    fn the_drive_waits_while_the_conversation_holds_the_creature() {
        let Some(mut scene) = scene("101per") else { return };
        let (i, _) = lying(&mut scene);
        let gait = Gait::default();
        scene.with_client(i, |c, b, t| c.anim.set_animation(ids::WALK, false, b, t));
        assert_eq!(current(&mut scene, i), ids::WALK);
        scene.drive_held = true;
        // While held by a conversation, active walk settles cleanly to PAUSE (no running in place)
        // and forward input does not restart WALK until released.
        for _ in 0..5 {
            assert!(driven(&mut scene, i, 2.0, &gait));
        }
        assert_eq!(current(&mut scene, i), ids::PAUSE, "held: settles walk to pause and ignores drive");
        scene.drive_held = false;
        driven(&mut scene, i, 2.0, &gait);
        assert_eq!(current(&mut scene, i), ids::WALK, "let go: forward drive resumes walk");
        driven(&mut scene, i, 0.0, &gait);
        assert_eq!(current(&mut scene, i), ids::PAUSE, "let go: zero drive settles to pause");
    }

    /// A creature playing an out-of-place animation (the cutscene groups 1200..1327 and 1600..1727
    /// CSWCObject::AnimationPlayOutOfPlace; 101kreia's 1201 "Kreia gets up") has its Gob at the origin
    /// the animation carrying it: its skin is drawn there too, with its rigid parts. Drawn at its placement, the
    /// skin stood off by the placement while the eyes and teeth (rigid) floated where the creature was.
    #[test]
    fn an_out_of_place_creatures_skin_goes_with_its_nodes() {
        let Some(mut scene) = scene("101per") else { return };
        let (i, _) = lying(&mut scene);
        let placed = Vec3::from(scene.instances[i].placed.position);
        assert!(placed.length() > 5.0, "a creature away from the origin");
        scene.instances[i].out_of_place = true;
        let t = scene.time + 0.1;
        scene.update(t);
        let root = scene.instances[i].world[0].w_axis.truncate();
        let skins: Vec<usize> = (0..scene.items.len()).filter(|&k| scene.items[k].instance == i && scene.items[k].skin.is_some()).collect();
        assert!(!skins.is_empty());
        for k in skins {
            let item = &scene.items[k];
            assert_eq!(scene.item_transform(item), glam::Mat4::IDENTITY);
            let (positions, _) = scene.skinned(item).unwrap();
            let centre = positions.iter().map(|p| Vec3::from(*p)).sum::<Vec3>() / positions.len() as f32;
            let world = scene.item_transform(item).transform_point3(centre);
            assert!(world.distance(root) < 3.0, "skin at {world}, the Gob's root at {root}");
        }
    }

    /// A server move with the server's animation known (the player's as PlaySim::player_animation syncs it):
    /// a jump of several metres in one frame keeps what shows, its rate too (ClientServerSyncHandler_Position
    /// sets a rate only for an animation that is not stationary); guessed from the
    /// distance (no server animation), the same move shows a walk.
    #[test]
    fn a_jump_keeps_the_conversations_animation() {
        let Some(mut scene) = scene("101per") else { return };
        let (i, looping) = lying(&mut scene);
        let gait = Gait::default();
        scene.with_client(i, |c, b, t| c.anim.set_animation(looping, false, b, t));
        scene.client_server_seen(i, ids::PAUSE);
        let at = Vec3::from(scene.instances[i].placed.position);
        let rate = scene.instances[i].rate;
        scene.drive_creature(i, &gait, at, 0.0, scene.client_last_server(i), Some(false), (1.7, 5.4), 1.0 / 30.0);
        scene.drive_creature(i, &gait, at + Vec3::new(4.0, 0.0, 0.0), 0.0, scene.client_last_server(i), Some(false), (1.7, 5.4), 1.0 / 30.0);
        assert_eq!(current(&mut scene, i), looping);
        assert_eq!(scene.instances[i].rate, rate, "the jump's distance sets no rate on a stationary animation");
        scene.drive_creature(i, &gait, at, 0.0, None, Some(false), (1.7, 5.4), 1.0 / 30.0);
        assert_eq!(current(&mut scene, i), ids::WALK, "guessed from the distance: a walk");
    }

    #[test]
    fn a_creature_the_server_moves_turns_as_the_sync_and_orient_correctly() {
        let Some(mut scene) = scene("101per") else { return };
        let (i, looping) = lying(&mut scene);
        let gait = Gait::default();
        let dt = 1.0 / 30.0;
        scene.with_client(i, |c, b, t| c.anim.set_animation(looping, false, b, t));
        scene.client_server_seen(i, ids::PAUSE);
        scene.client_movement_state(i, Some(1));
        let at = Vec3::from(scene.instances[i].placed.position);
        // Facing east (0) first.
        let mut facing = 1.0;
        for _ in 0..120 {
            facing = scene.drive_creature(i, &gait, at, 0.0, scene.client_last_server(i), Some(false), (1.7, 5.4), dt);
        }
        assert!(facing.abs() < 1e-3, "{facing}");
        // A jump north while the server faces it south.
        let facing = scene.drive_creature(i, &gait, at + Vec3::new(0.0, 4.0, 0.0), -std::f32::consts::FRAC_PI_2, scene.client_last_server(i), Some(false), (1.7, 5.4), dt);
        assert!(facing < 0.0, "it turns toward the server's facing (south), not the way it went: {facing}");
        // Its walk showing, 0 (walking), standing where it was: neither turn runs.
        let here = at + Vec3::new(0.0, 4.0, 0.0);
        for _ in 0..120 {
            scene.drive_creature(i, &gait, here, 0.0, scene.client_last_server(i), Some(false), (1.7, 5.4), dt);
        }
        scene.client_server_seen(i, ids::WALK);
        scene.with_client(i, |c, b, t| c.anim.set_animation(ids::WALK, false, b, t));
        scene.client_movement_state(i, Some(0));
        let before = scene.drive_creature(i, &gait, here, 0.0, scene.client_last_server(i), Some(false), (1.7, 5.4), dt);
        let after = scene.drive_creature(i, &gait, here, std::f32::consts::FRAC_PI_2, scene.client_last_server(i), Some(false), (1.7, 5.4), dt);
        assert_eq!(before, after, "no turn for a walk that does not move with 0");
        scene.client_movement_state(i, Some(1));
        let turned = scene.drive_creature(i, &gait, here, std::f32::consts::FRAC_PI_2, scene.client_last_server(i), Some(false), (1.7, 5.4), dt);
        assert!(turned > after, "{turned} {after}");
    }

    #[test]
    fn a_placeables_dialogue_animation_reaches_its_client_placeable() {
        use crate::ingame_dialog_anim::DialogObjects;
        use crate::ingame_dialog_scene::Placeables;
        use crate::object_base::{CLOSE, ObjectBase, OPEN, PlaceableDriver, Seen};
        let Some(mut scene) = scene("101per") else { return };
        let mut driver = PlaceableDriver::default();
        // animations.2da from the scene; placeables.2da and the sounds are not needed for the animation.
        driver.load(&scene, |_| None);
        let table = crate::object_anim::Table::new(scene.animations.as_ref().unwrap());
        // A placeable whose model opens (has the open number's animation).
        let placeables: Vec<usize> = (0..scene.instances.len()).filter(|&i| scene.instances[i].placed.kind == ObjectKind::Placeable).collect();
        let &i = placeables.iter().find(|&&i| ObjectBase { scene: &mut scene, instance: i, table: &table }.has(OPEN)).expect("a placeable of 101PER that opens");
        let id = 0x4242;
        let position = scene.instances[i].placed.position;
        driver.frame(&mut scene, id, i, Seen { open: 0, animation: 0, appearance: 0, position }, 33);
        assert_eq!(driver.current(id), Some(CLOSE));
        let none = |_: u32| None;
        let placeable_of = move |q: u32| (q == id).then_some(i);
        let server_animation = move |q: u32| (q == id).then_some(CLOSE);
        let mut objects = SceneObjects { scene: &mut scene, instance_of: &none, party: [None; 3], placeables: Some(Placeables { driver: &mut driver, instance_of: &placeable_of, server_animation: &server_animation }) };
        assert!(objects.resolves(id) && objects.is_client_object(id) && objects.is_placeable(id) && !objects.is_creature(id));
        assert_eq!(objects.current_animation(id), CLOSE);
        objects.set_animation(id, OPEN, false);
        assert_eq!(objects.current_animation(id), OPEN, "the client placeable's SetAnimation took it");
        assert_eq!(objects.placeable_animation(id), Some(CLOSE));
        let mut without = SceneObjects { scene: &mut scene, instance_of: &none, party: [None; 3], placeables: None };
        assert!(!without.resolves(id) && !without.is_placeable(id));
        without.set_animation(id, CLOSE, false);
    }

    /// The same under `--client messages`: the client placeable is the render client's (client_doors.rs `Things`, made by
    /// the 'A' record and kept by the 'U' records), not the viewer's driver (which that path never feeds), and
    /// SetDialogAnimations' placeable branch reaches it all the same.
    #[test]
    fn a_placeables_dialogue_animation_reaches_the_render_clients_placeable() {
        use crate::client_doors::Things;
        use crate::ingame_dialog_anim::DialogObjects;
        use crate::ingame_dialog_scene::Placeables;
        use crate::object_base::{CLOSE, DialogPlaceables, ObjectBase, OPEN};
        let Some(mut scene) = scene("101per") else { return };
        let mut things = Things::default();
        things.set_tables(scene.animations.as_deref(), None, None, None, None);
        let table = crate::object_anim::Table::new(scene.animations.as_ref().unwrap());
        let placeables: Vec<usize> = (0..scene.instances.len()).filter(|&i| scene.instances[i].placed.kind == ObjectKind::Placeable).collect();
        let &i = placeables.iter().find(|&&i| ObjectBase { scene: &mut scene, instance: i, table: &table }.has(OPEN)).expect("a placeable of 101PER that opens");
        let id = 0x4343;
        assert_eq!(DialogPlaceables::current(&things, id), None, "no client placeable before the 'A' record made it");
        let position = scene.instances[i].placed.position;
        things.made_placeable(id, position, 0);
        assert!(DialogPlaceables::current(&things, id).is_some());
        let none = |_: u32| None;
        let placeable_of = move |q: u32| (q == id).then_some(i);
        let server_animation = move |q: u32| (q == id).then_some(CLOSE);
        let mut objects = SceneObjects { scene: &mut scene, instance_of: &none, party: [None; 3], placeables: Some(Placeables { driver: &mut things, instance_of: &placeable_of, server_animation: &server_animation }) };
        assert!(objects.resolves(id) && objects.is_client_object(id) && objects.is_placeable(id) && !objects.is_creature(id));
        objects.set_animation(id, OPEN, false);
        assert_eq!(objects.current_animation(id), OPEN, "the render client's placeable took SetAnimation");
        assert_eq!(objects.placeable_animation(id), Some(CLOSE));
    }
}
