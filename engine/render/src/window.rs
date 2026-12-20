//! The interactive viewer: a window with a free camera over the scene, or (--play) the player
//! walking the area's walkmesh with the camera following.
//!
//! Controls: hold the right mouse button and move to look; W/S forward and back, A/D
//! sideways, Q/E down and up, Shift to move faster; P prints the camera as a --camera
//! argument; F12 saves a screenshot (redemption-N.png); Space pauses animation; Escape quits.
//! With --play, W/S drive the player forward and back and Z/C sideways relative to the camera
//! (running, as the game's player does; Shift walks), A/D turn the camera (the game's rotate
//! keys), the right mouse button held is the game's mouse look, Tab switches to the free
//! camera and back, and F4 saves the game (`save_game`, set by redemption main for --save-to).
//! The camera is the game's follow camera (follow.rs); creatures move and animate as motion.rs
//! says.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

use glam::{Vec2, Vec3};

use crate::camera::Camera;
use crate::follow::{FollowCamera, FollowInput};
use crate::gpu::{Gpu, Options};
use crate::motion::{Mover, PlayMotion};
use crate::overlay::{Framed, Overlay, Request, SaveRequest, Takeover};
use crate::player::{Ground, Moved, PlayerController, Route, World};
use crate::scene::Scene;

/// Mouse look: degrees of turn per pixel of mouse travel (the game turns by its Mouse
/// Sensitivity × CExoInput's travel, whose unit isn't pixels; this is the viewer's scale).
const MOUSE_LOOK_DEGREES: f32 = 0.15;

/// --play: the player on the walkmesh, its creature in the scene, and the follow camera.
pub struct Play {
    pub player: PlayerController,
    pub world: World,
    /// The player as the walk tests see it.
    pub walker: tsl_walkmesh::Walker,
    /// The player's creature, if its model loaded.
    pub instance: Option<usize>,
    /// The game's follow camera (follow.rs) and this frame's input to it (the window or
    /// --drive sets it before each frame; the one-shot parts are cleared after).
    pub follow: FollowCamera,
    pub follow_input: FollowInput,
    /// Whether the keys walk the player (else they fly the free camera).
    pub driving: bool,
    /// Doors whose animations are opening or closing them, and when (scene time) the door's
    /// new state takes effect (its walkmesh with it): the animation's "door" event, else its
    /// end (MoveNextDoorState).
    pub doors: Vec<(tsl_world::ObjectId, f32)>,
    /// The player's subareas and the area's transition state (player.rs), for --play without a
    /// server: with one (--scripts' overlay) the server's handlers decide (`server_travel`).
    pub travel: crate::player::Travel,
    /// Set by an overlay whose simulation runs the server (--scripts): the player's moves reach
    /// the server's subareas and transition handlers there, and `travel` isn't run.
    pub server_travel: bool,
    /// G: a walk to the next waypoint the server's pathfinder planned (the area's path points
    /// and pathfinding scratch, the last waypoint chosen); keys cancel it.
    pub route: Option<Route>,
    /// The creature G's route met at its last step, waiting for the server walk's way round it (`Route::walk_round`, which
    /// the overlay holding the simulation runs before the next frame); a frame that finds it still here ends the walk.
    /// Its id is in the WALKING world's numbering (`world`: --play's own copy of the area under `World::Sim`, whose creatures
    /// are numbered of their own; the server's under `World::Server`, where it is the simulation's): the overlay maps it with
    /// `walk_creatures::sim_creature_met` before the simulation is asked about it, and nothing else may.
    pub route_detour: Option<u32>,
    pub paths: tsl_sim::path::Paths,
    pub waypoint: usize,
    /// The keys' drive and the moving creatures (motion.rs).
    pub motion: PlayMotion,
    /// The free look, death and navigate cameras (camera_view.rs): one up runs instead of the
    /// follow camera.
    pub modes: crate::camera_view::ModeCameras,
    /// The party's formation offsets as the simulation holds them (CSWParty and, which InvertFormation mirrors
    /// when the followers double back on a walk and a module change keeps): put there by the simulation's frame so the next
    /// module's arrival (main.rs `travel_to`) places the scene's party members by it, as PositionParty does. None before the
    /// simulation has said.
    pub party_formation: Option<[[f32; 3]; 2]>,
    /// Opt-in Redeemed combat playtest override (`false` in 100% vanilla mode): when `true`,
    /// `Play::frame` leaves `self.instance`'s evaluated `PoseGraph` pose untouched while still
    /// updating attached heads/weapons/sabers and the rest of the scene.
    pub pose_override: bool,
    /// Opt-in render-only hitstop micro-shake offset (`Vec3::ZERO` in 100% vanilla mode).
    pub shake_offset: Vec3,
    /// Opt-in locomotion speed multiplier (`1.0` in 100% vanilla mode; e.g. `1.50` under Master Force Speed).
    pub speed_multiplier: f32,
    /// True while the controlled creature is debilitated (stunned, horrified, paralyzed, frozen):
    /// blocks WASD / route movement so the player cannot walk out of crowd control.
    pub debilitated: bool,
    /// True while the controlled creature has active stealth mode (`perception.stealth_mode != 0`).
    pub stealth: bool,
    /// True while the controlled creature has the Stealth Run feat (`feat.2da` row 197 / `0xc5`).
    pub stealth_run: bool,
    /// Active overlay/cutscene/security-camera override so `Scene::set_view` and `step_sight`
    /// evaluate visibility from the actual displayed camera rather than the follow camera (R2-20).
    pub view_override: Option<Camera>,
}

/// Optional opt-in combat playtest & controls menu hook installed on [`Viewer`] only when
/// `--redeemed-pack` is active (`None` = 100% vanilla behavior).
pub trait PlaytestHook {
    /// Whether the modal controls/keybind menu is currently open (pauses driving & look).
    fn menu_open(&self) -> bool {
        false
    }

    /// Whether the hook currently captures movement & camera sticks (modal overlay OR radial wheel).
    fn captures_sticks(&self) -> bool {
        self.menu_open()
    }

    /// Gameplay dt multiplier (`1.0` normally; `0.22` during bullet-time Radial Style Wheel).
    fn time_scale(&self) -> f32 {
        1.0
    }

    /// Processes the live controller frame; returning `true` consumes button events so vanilla
    /// `gamepad::menu_events` does not clash with Redeemed action-combat bindings.
    fn on_pad(
        &mut self,
        _pad_name: &str,
        _pad_ids: Option<(u16, u16)>,
        _frame: Option<&crate::gamepad::PadFrame>,
        _scene: &mut Scene,
        _play: Option<&mut Play>,
    ) -> bool {
        false
    }

    /// Processes a keyboard key event; returning `true` consumes it.
    #[allow(clippy::too_many_arguments)]
    fn on_key(
        &mut self,
        _code: KeyCode,
        _pressed: bool,
        _repeat: bool,
        _shift: bool,
        _alt: bool,
        _scene: &mut Scene,
        _play: Option<&mut Play>,
    ) -> bool {
        false
    }

    /// Cursor movement in physical window pixels.
    fn on_mouse_move(&mut self, _x: f32, _y: f32, _window: (u32, u32)) {}

    /// Mouse button press/release; returning `true` consumes it.
    fn on_mouse_button(
        &mut self,
        _button: MouseButton,
        _pressed: bool,
        _looking: bool,
        _scene: &mut Scene,
        _play: Option<&mut Play>,
    ) -> bool {
        false
    }

    /// Runs right before `Play::frame`: may advance the Redeemed controller, apply root motion
    /// and pose override, and return the locomotion input passed to `Play::frame`.
    #[allow(clippy::too_many_arguments)]
    fn pre_play_frame(
        &mut self,
        _dt: f32,
        _paused: bool,
        input: Vec2,
        _walking: bool,
        _scene: &mut Scene,
        _play: &mut Play,
    ) -> Vec2 {
        input
    }

    /// Runs right after `Play::frame`: handles hitstop trail freeze, impact sparks/audio,
    /// controller rumble, and optional subtle title telemetry suffix.
    fn post_play_frame(
        &mut self,
        _dt: f32,
        _paused: bool,
        _raw_input: Vec2,
        _scene: &mut Scene,
        _play: &mut Play,
        _pad: Option<&mut (dyn crate::gamepad::Pad + 'static)>,
    ) -> Option<String> {
        None
    }

    /// Called after a module transition replaces `scene` and `play`.
    fn on_module_loaded(&mut self, _scene: &mut Scene, _play: &mut Play) {}

    /// Draws the opt-in Redeemed combat HUD, bullet-time Radial Style Wheel, and/or 4-tab overlay.
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _target: &wgpu::TextureView,
        _format: wgpu::TextureFormat,
        _size: (u32, u32),
        _gamma: f32,
        _camera: &Camera,
    ) {
    }
}

/// How near a door the player must be to open or close it with E.
const DOOR_REACH: f32 = 3.0;

/// E's door: the nearest door of `area` within reach in front of a player at `at` facing `facing` (radians), its
/// open state and tag.
pub fn door_ahead(area: &crate::area::SimArea, at: Vec3, facing: f32) -> Option<(tsl_world::ObjectId, u8, String)> {
    let ahead = Vec3::new(facing.cos(), facing.sin(), 0.0);
    area.objects
        .values()
        .filter_map(|t| match t {
            tsl_sim::Thing::Door(d) => Some((d.object.id, Vec3::from(d.object.position()), d.current_open_state, String::from_utf8_lossy(&d.object.tag).into_owned())),
            _ => None,
        })
        .filter(|(_, p, _, _)| {
            let to = *p - at;
            to.length() <= DOOR_REACH && to.truncate().dot(ahead.truncate()) > 0.0
        })
        .min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)))
        .map(|(id, _, state, tag)| (id, state, tag))
}

/// F4's save: the game as --play has it, written somewhere; the line to print.
pub type SaveGame = Box<dyn Fn(&Play, Option<&tsl_sim::server::Server>) -> Result<String, String>>;

impl Play {
    /// The log line for a route that a closed door ended: the nearest closed door round the player and its lock.
    fn route_blocked_by_door(ground: Ground<'_>, at: Vec3) -> String {
        let door = match ground {
            Ground::Sim(sim) => sim
                .things()
                .filter_map(|t| match t {
                    tsl_sim::Thing::Door(d) if d.current_open_state == tsl_sim::door::CLOSED => Some((Vec3::from(d.object.position()).distance(at), format!("{} (the walking world's {:#x}, {})", String::from_utf8_lossy(&d.object.tag), d.object.id.0, if d.locked != 0 { "locked" } else { "unlocked" }))),
                    _ => None,
                })
                .filter(|(distance, _)| *distance < 3.0)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, name)| name),
            Ground::Walls(_) | Ground::None => None,
        };
        format!(
            "ui: the walk ends at {:.2},{:.2},{:.2}: a closed door is in the way ({}); the game opens no door on a route, the route is dropped; click the door or press E",
            at.x,
            at.y,
            at.z,
            door.as_deref().unwrap_or("no closed door within 3 m: another object")
        )
    }

    /// One frame of --play: the keys' `input` (x right, y forward, camera-relative; `walking`
    /// halves it) drives the player, or G's route walks it; the creatures the simulation moves
    /// follow; the follow camera takes `follow_input` and follows; with `advance` the scene's
    /// time moves on by `dt`. A transition that goes. `server`: the server's current area, which
    /// `World::Server` walks on (`--client messages`; the overlay holding the simulation hands it in).
    pub fn frame(&mut self, scene: &mut Scene, input: Vec2, walking: bool, dt: f32, advance: bool, server: Option<&crate::area::SimArea>) -> Option<tsl_sim::transition::Destination> {
        let ground = self.world.ground(server);
        if self.world.is_server() && matches!(ground, Ground::None) && (input != Vec2::ZERO || self.route.is_some()) {
            println!("ui: the walk does nothing: the walking world is the server's area and no server area was handed in this frame");
        }
        if let Some(creature) = self.route_detour.take() {
            // Nobody ran the server walk's way round (no simulation here): the walk ends at the creature.
            let at = self.player.pos;
            println!("ui: G's walk ends blocked at {:.2},{:.2},{:.2}: creature {creature:#x} of the walking world is in the way and no simulation is here to plot the way round it", at.x, at.y, at.z);
            self.route = None;
        }
        let from = self.player.pos;
        // G's walk that has reached its last point is over: the server's moves of the player show again
        // (a route left empty kept dropping them, so a click's action after a `goto=` never moved it).
        if self.route.as_ref().is_some_and(|r| r.points.is_empty()) {
            self.route = None;
        }
        // : the client's movement input (the keys, or G's route) is moving the player.
        // While paused (`!advance`), freeze movement, facing, creatures, and camera shake so the
        // body cannot slide away from attached heads/weapons whose bone poses don't update (R2-18).
        if advance {
            let input = if self.debilitated { Vec2::ZERO } else { input };
            if self.debilitated {
                self.route = None;
            }
            scene.input_moving = input != Vec2::ZERO || self.route.is_some();
            // The module camera's orientation as the stick camera set it last frame
            // (Control_SetCameraOrientation: YawPitchRoll(the look yaw, the look pitch, 0)).
            let camera = crate::head_turn::yaw_pitch_roll(self.follow.look_yaw, self.follow.look_pitch, 0.0);
            let motion = &mut self.motion;
            // The server moved the player's creature (motion.rs `server_move`): no keys and no G
            // route, it is shown as the client shows any creature the server moves.
            let server = if input == Vec2::ZERO && self.route.is_none() { motion.server_move.take() } else { motion.server_move.take().and(None) };
            // The keys' drive: its forward speed for (Scene::drive_pick).
            let mut driven = None;
            let (animation, shown) = if let Some((pos, facing, running)) = server {
                motion.drive.reset();
                motion.control.reset_drive_acceleration();
                self.player.pos = pos;
                self.player.facing = facing;
                let mult = if self.speed_multiplier.is_finite() && self.speed_multiplier > 0.0 { self.speed_multiplier.clamp(0.1, 4.0) } else { 1.0 };
                let (w, r) = (self.player.walk_speed * mult, self.player.run_speed * mult);
                match self.instance {
                    // The animation is the server's as its updates synced it (PlaySim::player_animation
                    // ClientServerSyncHandler_Animation ): with one, nothing is guessed from the
                    // distance moved (a jump moves the creature with no animation of its own).
                    Some(instance) => (None, scene.drive_creature(instance, &motion.gait, pos, facing, scene.client_last_server(instance), Some(running), (w, r), dt)),
                    None => {
                        let animation = motion.player.observe(&motion.gait, pos, facing, Some(running), (w, r), dt);
                        (Some(animation), motion.player.angle())
                    }
                }
            } else if input != Vec2::ZERO || self.route.is_none() {
                // The keys drive the player: CSWPlayerControlCamRelative::Control (control.rs) on
                // ProcessInput's axes, the step through the walkmesh (player.rs `Driven`).
                if input != Vec2::ZERO {
                    self.route = None;
                }
                let (up_down, left_right) = crate::player::drive_axes(input.y, input.x);
                motion.control.set_up_down(up_down);
                motion.control.set_left_right(left_right);
                motion.control.set_player_walking(walking as u32);
                let walk = ground.walking(&self.walker);
                let mut numbers = crate::player::drive_numbers_for(&motion.gait, self.stealth, self.stealth_run);
                if self.speed_multiplier != 1.0
                    && self.speed_multiplier.is_finite()
                    && let Some(c) = numbers.creature.as_mut()
                {
                    let mult = self.speed_multiplier.clamp(0.1, 4.0);
                    c.max_speed *= mult;
                    c.walk_speed *= mult;
                    c.accel *= mult;
                }
                let mut host = crate::player::Driven {
                    player: &mut self.player,
                    walk: &walk,
                    orientation: &mut motion.orientation,
                    camera,
                    numbers,
                    speed: &mut motion.drive.speed,
                    rate: 0.0,
                    turn: 0.0,
                    moved: Moved::Idle,
                };
                motion.control.control(&mut host, dt);
                motion.drive.velocity = Vec2::new(motion.control.state[0], motion.control.state[1]);
                motion.player = Mover { last: Some(self.player.pos), facing: Vec2::from_angle(self.player.facing) };
                if let Some(instance) = self.instance {
                    scene.set_mover(instance, motion.player);
                }
                driven = Some((motion.drive.speed, motion.gait));
                (Some(motion.drive.animation(&motion.gait)), self.player.facing)
            } else {
                // G's walk, as the server moves a creature along its path: the client shows it as
                // it shows any creature the server moves (the walk's rate, the turn in place).
                motion.drive.reset();
                motion.control.reset_drive_acceleration();
                let mult = if self.speed_multiplier.is_finite() && self.speed_multiplier > 0.0 { self.speed_multiplier.clamp(0.1, 4.0) } else { 1.0 };
                let route_run = !walking && !(self.stealth && !self.stealth_run);
                let moved = self.route.as_mut().map(|route| self.player.follow_scaled(&ground.walking(&self.walker), route, route_run, dt, mult));
                let detour = self.player.met.filter(|_| moved == Some(Moved::Blocked) && self.route.as_ref().is_some_and(|r| r.request.is_some()));
                if let Some(creature) = detour {
                    let at = self.player.pos;
                    println!("ui: G's walk meets creature {creature:#x} of the walking world at {:.2},{:.2},{:.2}: the server walk's way round it is asked", at.x, at.y, at.z);
                    self.route_detour = Some(creature);
                } else if moved == Some(crate::player::Moved::Blocked) {
                    let at = self.player.pos;
                    if self.player.refused == Some(tsl_walkmesh::DirectLine::Object) {
                        println!("{}", Play::route_blocked_by_door(ground, at));
                    }
                    let why = match self.player.refused {
                        Some(tsl_walkmesh::DirectLine::Object) => "a door or placeable is in the way",
                        Some(tsl_walkmesh::DirectLine::Creature) => "a creature is in the way",
                        Some(_) => "the step test refused the step",
                        None => "no height for the step on the walkmesh, or the query declined",
                    };
                    println!("ui: G's walk ends blocked at {:.2},{:.2},{:.2}: {why}", at.x, at.y, at.z);
                    self.route = None;
                }
                let mult = if self.speed_multiplier.is_finite() && self.speed_multiplier > 0.0 { self.speed_multiplier.clamp(0.1, 4.0) } else { 1.0 };
                let (w, r) = (self.player.walk_speed * mult, self.player.run_speed * mult);
                let route_run = !walking && !(self.stealth && !self.stealth_run);
                match self.instance {
                    Some(instance) => (None, scene.drive_creature(instance, &motion.gait, self.player.pos, self.player.facing, None, Some(route_run), (w, r), dt)),
                    None => {
                        let animation = motion.player.observe(&motion.gait, self.player.pos, self.player.facing, Some(route_run), (w, r), dt);
                        (Some(animation), motion.player.angle())
                    }
                }
            };
            if let Some(instance) = self.instance {
                // Models face +Y.
                scene.set_transform(instance, self.player.pos + self.shake_offset, shown - std::f32::consts::FRAC_PI_2);
                if !self.pose_override
                    && let Some(animation) = animation
                {
                    let picked = driven.is_some_and(|(speed, gait)| scene.drive_pick(instance, speed, &gait, dt));
                    if !picked {
                        scene.set_motion(instance, &animation);
                    }
                }
            }
            // When the simulation server drives creatures (`server_travel`), `PlaySim::frame` already
            // drove every creature this frame; running `Play::move_creatures` again would compute
            // zero delta from `mover.last` and snap walking droids/NPCs back to pause every frame (R2-46).
            if !self.server_travel {
                Play::move_creatures(&mut self.motion, self.instance, scene, ground, dt);
            }
            // The module's camera shake: the offsets
            // the stick camera's look adds (src/follow.rs ModuleShake; the shake option taken as on).
            if let Some(offsets) = scene.vfx.shake.frame(dt, true, &mut || scene.rand.rand()) {
                self.follow.shake = offsets;
            }
        } else {
            scene.input_moving = false;
            self.motion.drive.velocity = Vec2::ZERO;
            self.motion.drive.speed = 0.0;
        }
        // The camera follows (CSWCameraOnAStick::Control, after the creatures moved).
        let rays = ground.rays_in(scene, self.motion.appearance.as_deref());
        if self.modes.active() {
            // The other camera instead (camera_view.rs); the free look turns the player only when running.
            if advance {
                self.player.facing = self.modes.turned_facing(self.player.facing, self.follow_input.turn, dt);
            }
            // The death camera of a game over is on the last party member killed, which is not always the player (camera_view.rs `death_on`).
            let (instance, position, facing) = match self.modes.death_subject.filter(|_| matches!(self.modes.other, Some(crate::camera_view::Other::Death(_)))) {
                Some((instance, position, facing)) => (Some(instance), position, facing),
                None => (self.instance, self.player.pos, self.player.facing),
            };
            let node = |name: &str| crate::camera_view::model_node(scene, instance, name);
            let table = self.motion.camerastyle.clone();
            let subject = crate::camera_view::Subject { node: &node, position, facing, table: table.as_deref(), row: self.motion.style };
            // The rotate keys (A/D) set the creature's turn rate in the free look, not modelled.
            self.modes.frame(&subject, dt, self.follow_input.tilt, 0.0, &rays);
        } else {
            self.follow.frame(self.player.pos, Vec3::Z, &self.follow_input, dt, &rays);
        }
        self.follow_input.turn = 0.0;
        self.follow_input.tilt = 0.0;
        if advance {
            // The creatures' own animation choices (CSWCCreature::AIUpdate), then the poses.
            if self.pose_override
                && let Some(instance) = self.instance
            {
                let saved_client = scene.instances.get_mut(instance).and_then(|i| i.client.take());
                scene.client_frame(dt);
                if let Some(inst) = scene.instances.get_mut(instance) {
                    inst.client = saved_client;
                    inst.animations.clear();
                    inst.overlay = None;
                    inst.then = None;
                    inst.weight = 1.0;
                }
            } else {
                scene.client_frame(dt);
            }
            let t = scene.time + dt;
            let camera = self
                .view_override
                .clone()
                .or_else(|| self.modes.camera(crate::camera::DEFAULT_FOV))
                .unwrap_or_else(|| self.follow.camera(crate::camera::DEFAULT_FOV));
            scene.set_view(camera.position, camera.orientation());
            scene.update(t);
            self.commit_doors(t);
        }
        // Subareas entered and left, and a transition that goes (the server's, when an
        // overlay runs one: Overlay::transition).
        if self.server_travel {
            return None;
        }
        self.travel(from, scene.time)
    }

    /// The creatures the simulation has moved walk or run where it puts them, turning the
    /// way they go (motion.rs, as the client shows a creature the server moves).
    fn move_creatures(motion: &mut PlayMotion, instance: Option<usize>, scene: &mut Scene, ground: Ground<'_>, dt: f32) {
        let Some(sim) = ground.sim() else { return };
        for i in 0..scene.instances.len() {
            if Some(i) == instance || scene.instances[i].attach.is_some() {
                continue;
            }
            let Some(id) = scene.instances[i].placed.object else { continue };
            let Some(c) = sim.creature(id) else { continue };
            let pos = Vec3::from(c.data.object.position());
            let [ox, oy, _] = c.data.object.orientation();
            let wanted = if ox == 0.0 && oy == 0.0 { 0.0 } else { oy.atan2(ox) };
            // Taken over once the simulation moves it from where it first stood (another world,
            // --scripts' simulation, may be moving the scene's creature meanwhile).
            if !motion.moved.contains(&i) {
                let first = *motion.sim_at.entry(i).or_insert(pos);
                if (pos - first).length() < 0.01 {
                    continue;
                }
                motion.moved.insert(i);
            }
            let gait = motion.gait_of(c.data.stats.appearance_type as usize);
            scene.drive_creature(i, &gait, pos, wanted, None, None, (1.7, 5.4), dt);
        }
    }

    /// E: the nearest door within reach in front of the player opens (away from the player) or,
    /// open, closes, playing its animation; its state takes effect at the animation's door
    /// event. The line to log (the door's tag and what it does), if one was used.
    /// The walking world's own copy is opened (`World::Sim`): with the server's area walked on (`World::Server`) the
    /// door is the server's, and the caller sends the open-door input instead (play_ui.rs, the default action's message).
    pub fn use_door(&mut self, scene: &mut Scene) -> Option<String> {
        let World::Sim(sim) = &mut self.world else { return None };
        let (door, state, tag) = door_ahead(sim, self.player.pos, self.player.facing)?;
        let set = if state == tsl_sim::door::CLOSED {
            sim.open_door(door, Some(self.player.pos.to_array()))
        } else {
            sim.close_door(door)
        };
        let set = set?;
        let (once, then): (&[&str], &[&str]) = match (state, set) {
            (_, tsl_sim::door::OPEN_FRONT) => (&["opening1"], &["opened1"]),
            (_, tsl_sim::door::OPEN_BACK) => (&["opening2", "opening1"], &["opened2", "opened1"]),
            (2, _) => (&["closing2", "closing1"], &["closed"]),
            _ => (&["closing1"], &["closed"]),
        };
        let instance = scene.instances.iter().position(|i| i.attach.is_none() && i.placed.object == Some(door));
        let timing = instance.and_then(|i| scene.play_once(i, once, then, &["door"]));
        let after = timing.map_or(0.0, |(length, event)| event.unwrap_or(length));
        self.doors.retain(|(d, _)| *d != door);
        self.doors.push((door, scene.time + after));
        Some(format!("door {tag} {} ({:.2} s to its door event)", if state == tsl_sim::door::CLOSED { "opening" } else { "closing" }, after))
    }

    /// The doors whose animations have reached their door events take their new states.
    fn commit_doors(&mut self, now: f32) {
        let World::Sim(sim) = &mut self.world else { return };
        self.doors.retain(|&(door, at)| {
            if now >= at {
                sim.commit_door(door);
                false
            } else {
                true
            }
        });
    }
}

impl Play {
    /// The follow camera as it stands, with `like`'s lens.
    pub fn camera(&self, like: &Camera) -> Camera {
        let camera = self.modes.camera(like.fov).unwrap_or_else(|| self.follow.camera(like.fov));
        Camera { near: like.near, far: like.far, ..camera }
    }

    /// Caps Lock: the free look on the player, or back to the follow camera (camera_view.rs).
    pub fn caps_lock(&mut self, scene: &Scene, server: Option<&crate::area::SimArea>) -> String {
        let from = self.follow.camera(crate::camera::DEFAULT_FOV);
        let rays = self.world.ground(server).rays_in(scene, self.motion.appearance.as_deref());
        let instance = self.instance;
        let node = |name: &str| crate::camera_view::model_node(scene, instance, name);
        let table = self.motion.camerastyle.clone();
        let subject = crate::camera_view::Subject { node: &node, position: self.player.pos, facing: self.player.facing, table: table.as_deref(), row: self.motion.style };
        self.modes.caps_lock(&subject, &from, &rays)
    }
}

struct Active {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
}

impl Drop for Active {
    fn drop(&mut self) {
        // Wait for any in-flight GPU work to drain before `surface` drops, preventing Vulkan
        // `Swapchain::release_resources` double-panics during unwind or device-lost recovery.
        let _ = self.gpu.device.poll(wgpu::PollType::Wait);
    }
}

pub type OnFrame = Box<dyn FnMut(&Scene, &Camera, Option<&Play>)>;

/// The game's window closed for the main menu (`Request::MainMenu`): main.rs ends the process with the main menu's exit code, which
/// the menu process that started the game waits for (newgame.rs `MAIN_MENU_EXIT`).
pub static LEFT_TO_MENU: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the game's window closed for the main menu (`LEFT_TO_MENU`).
pub fn left_to_menu() -> bool {
    LEFT_TO_MENU.load(std::sync::atomic::Ordering::Relaxed)
}

pub struct Viewer {
    pub scene: Scene,
    pub camera: Camera,
    pub options: Options,
    pub title: String,
    pub play: Option<Play>,
    /// A world that runs beside the view (redemption --scripts: the simulation's scripts and
    /// actions), told each frame's seconds; it moves what it moves in the scene.
    pub world: Option<Box<dyn FnMut(f32, &mut Scene)>>,
    /// Loads the module a transition leads to (player.rs; redemption main sets it).
    pub load_module: Option<crate::player::LoadModule>,
    /// F4: saves the game as --play has it (redemption main sets it); the line to print.
    pub save_game: Option<SaveGame>,
    /// The save screen's Load: a slot loaded in place of the scene (redemption main sets it).
    pub load_save: Option<crate::player::LoadSave>,
    /// The save screen's Save, and F4 with --saves: the game written into a slot.
    pub save_slot: Option<crate::player::SaveSlot>,
    /// F4 quicksaves into the saves folder's slot 0 (--saves given).
    pub quicksave: bool,
    /// Called once a frame after the step, with the scene, the camera and --play's state
    /// (redemption main sets it for --sound: the listener and the area's sound).
    pub on_frame: Option<OnFrame>,
    /// Stops non-music area ambience/loops/voices while keeping continuous music playing through loading.
    pub prepare_load_sound: Option<Box<dyn FnMut()>>,
    /// Switches area audio to the destination module (preserving playback position on identical tracks).
    pub enter_sound: Option<Box<dyn FnMut(&str)>>,
    /// True only when left mouse button was pressed while the loading screen was already waiting,
    /// so releasing a movement click held into a loading zone cannot prematurely dismiss the screen.
    loading_click_down: bool,
    /// A GUI over the scene (overlay.rs; redemption HUD and conversation window): it gets the
    /// input first and is drawn after the scene.
    pub overlay: Option<Box<dyn Overlay>>,
    /// Optional opt-in Redeemed combat playtest & controls menu hook (`None` in vanilla mode).
    pub playtest: Option<Box<dyn PlaytestHook>>,
    /// Opt-in Tier-3 `.glb` PBR character model overrides (`--redeemed-pack` `[models]`).
    pub redeemed_models: std::collections::HashMap<String, std::path::PathBuf>,
    /// Subtle window title suffix reported by `playtest` (empty in vanilla mode).
    playtest_title: String,
    /// A movie (or the like) in the window in place of the scene.
    takeover: Option<Box<dyn Takeover>>,
    /// A module move the overlay's simulation handed over while its movies were still to play:
    /// taken once they are over (`Overlay::movies_pending`).
    pending_travel: Option<tsl_sim::transition::Destination>,
    active: Option<Active>,
    /// Kept separate from `active` so a live GPU driver update / device loss can recreate
    /// `Instance + Surface + Gpu` without destroying the OS window or losing game state.
    window: Option<Arc<Window>>,
    /// True while the window is minimized (0x0 inner size): skips swapchain configure/present.
    minimized: bool,
    /// Backoff deadline before retrying GPU recreation after a driver reset.
    gpu_retry_at: Option<Instant>,
    /// Remembered V-Sync preference across GPU recreations.
    vsync: bool,
    /// The overlay asked for the main menu (`Request::MainMenu`): the window closes after this frame's requests.
    leave_to_menu: bool,
    instance: wgpu::Instance,
    keys: HashSet<KeyCode>,
    /// The controller (gamepad.rs; None: none found or --no-pad) and its last frame.
    pub pad: Option<Box<dyn crate::gamepad::Pad>>,
    pad_last: crate::gamepad::PadFrame,
    /// Latched left-stick menu direction `(x, y)` in `-1..=1` for GUI/Dialog navigation (R2-12).
    pad_stick_dir: (i8, i8),
    /// Latched analog trigger state `(LT, RT)` for rising-edge party-leader switching.
    pad_triggers_down: (bool, bool),
    /// The standalone input layer fed beside the viewer's own input (exo_backend.rs; redemption main sets it with --play).
    pub exo: Option<crate::exo_backend::ExoFeed>,
    looking: bool,
    look_raw: bool,
    /// : the left button held ( sets it on a press, clears it on the
    /// release); with mouse look it drives forward (input::mouse_drive). `mouse_driving` is whether it did
    /// last frame (its log line).
    left_held: bool,
    mouse_driving: bool,
    /// The module camera's field of view (the camera style's, as the load gives it): --play's camera takes it
    /// back when a conversation's camera, which has its own, lets go ([`play_like`]).
    play_fov: f32,
    /// The mouse's travel since the last frame while looking (mouse look's input).
    mouse: Vec2,
    last: Instant,
    paused: bool,
    /// The focus's pause (the server's pause state 2: DeactivateRenderWindow and
    /// ActivateRenderWindow, focus.rs), apart from the player's own (`paused`); only when
    /// `focus_pause` is on.
    focus: crate::focus::State,
    focus_paused: bool,
    /// The setting: pause the game while the window is in the background, as the engine does. Off
    /// unless redemption main turns it on (focus.rs `pause_setting`: --focus-pause, the ini's
    /// `[Game Options] PauseOnFocusLoss`, TSL_FOCUS_PAUSE).
    pub focus_pause: bool,
    shots: u32,
    /// Frames since `fps_since`, for the title's frame rate.
    frames: u32,
    fps_since: Instant,
    /// The mouse cursor the overlay asked for, applied when the event loop is at hand.
    cursor_pending: Option<crate::overlay::WindowCursor>,
    /// The cursor is confined to the window (`WindowCursor::Grabbed`).
    cursor_grabbed: bool,
    /// A warp of the system cursor (x, y from the window's bottom) the window applies in about_to_wait.
    warp_pending: Option<(i32, i32)>,
}

impl Viewer {
    /// The module camera's field of view (see `play_fov`).
    pub fn set_play_fov(&mut self, fov: f32) {
        self.play_fov = fov;
    }

    pub fn new(scene: Scene, camera: Camera, options: Options, title: String) -> Viewer {
        let play_fov = camera.fov;
        Viewer {
            leave_to_menu: false,
            scene,
            camera,
            options,
            title,
            play: None,
            world: None,
            load_module: None,
            save_game: None,
            load_save: None,
            save_slot: None,
            quicksave: false,
            on_frame: None,
            prepare_load_sound: None,
            enter_sound: None,
            loading_click_down: false,
            overlay: None,
            playtest: None,
            redeemed_models: std::collections::HashMap::new(),
            playtest_title: String::new(),
            takeover: None,
            pending_travel: None,
            active: None,
            window: None,
            minimized: false,
            gpu_retry_at: None,
            vsync: true,
            instance: wgpu::Instance::new(&wgpu::InstanceDescriptor::default()),
            keys: HashSet::new(),
            pad: None,
            pad_last: crate::gamepad::PadFrame::default(),
            pad_stick_dir: (0, 0),
            pad_triggers_down: (false, false),
            exo: None,
            looking: false,
            look_raw: false,
            left_held: false,
            mouse_driving: false,
            play_fov,
            mouse: Vec2::ZERO,
            last: Instant::now(),
            paused: false,
            focus: crate::focus::State::default(),
            focus_paused: false,
            focus_pause: false,
            shots: 0,
            frames: 0,
            fps_since: Instant::now(),
            cursor_pending: None,
            cursor_grabbed: false,
            warp_pending: None,
        }
    }

    pub fn run(mut self) -> Result<(), String> {
        crate::winit_loop::run(&mut self)
    }

    fn loading_waiting(&self) -> bool {
        self.overlay.as_deref().is_some_and(|o| o.loading_waiting())
    }

    fn confirm_loading_screen(&mut self) {
        if !self.loading_waiting() {
            return;
        }
        if let Some(o) = self.overlay.as_mut() {
            o.loading_confirm();
        }
        self.loading_click_down = false;
        self.keys.clear();
        self.left_held = false;
        self.mouse = Vec2::ZERO;
        self.last = Instant::now();
    }

    /// Mouse look as ProcessInput takes it:, inverted by CClientOptions +8 bit 1
    /// ("Mouse Look") outside input classes 2 and 3 (the overlay's answer; never for the free
    /// camera). The overlay hears of each change.
    fn update_look(&mut self) {
        let driving = self.play.as_ref().is_some_and(|p| p.driving);
        let inverted = driving && self.overlay.as_ref().is_some_and(|o| o.mouse_look_inverted());
        let look = self.look_raw != inverted;
        if look != self.looking {
            self.looking = look;
            self.mouse = Vec2::ZERO;
            if let Some(o) = self.overlay.as_mut() {
                o.mouse_look(look);
            }
        }
    }

    /// DeactivateRenderWindow / ActivateRenderWindow (focus.rs) on winit's Focused: the game paused
    /// while the window is in the background (unless it was paused that way before), the input
    /// off and on. Only with the setting on (`focus_pause`); without it the game runs on in the
    /// background, which is the standalone's default and not the game's behaviour.
    fn focus_changed(&mut self, gained: bool) {
        if !self.focus_pause {
            return;
        }
        let mut host = ViewerFocus { paused: &mut self.focus_paused, gamma: self.options.gamma };
        if gained {
            crate::focus::activate(&mut self.focus, &mut host);
        } else {
            crate::focus::deactivate(&mut self.focus, &mut host, 0);
        }
    }

    fn step(&mut self) {
        // Clock rule (frame_clock.rs): a window keeps the game's wall clock; the game's main loop reads GetHighResolutionTimer.
        let now = Instant::now();
        // The wall clock's reading for what runs on it (the conversation's input holds), before the returns below:
        // a movie's time and a waiting module move's count as the game's timer counts them.
        if let Some(o) = self.overlay.as_mut() {
            o.wall_clock();
        }
        if self.takeover.is_some() {
            // The world waits (the script thread is in WaitForMovie).
            self.last = now;
            return;
        }
        if self.loading_waiting() {
            // Loading is complete and holding on the load screen artwork/hint until the player
            // presses A / Start / Space / Enter / Click. Poll only controller confirm; freeze sim.
            let _ = self.poll_pad();
            self.last = now;
            return;
        }
        let pt_scale = self.playtest.as_ref().map_or(1.0, |p| p.time_scale());
        let dt = (now - self.last).as_secs_f32().min(0.1) * self.overlay.as_ref().map_or(1.0, |o| o.time_scale()) * pt_scale;
        self.last = now;
        // A module move that waited for the movies before it (PlayMovie, then StartNewModule):
        // they are over, so it goes now.
        // Until then the world waits, as for a takeover (the next redraw starts the movie).
        if self.pending_travel.is_some() {
            if self.overlay.as_ref().is_some_and(|o| o.movies_pending()) {
                return;
            }
            if let Some(destination) = self.pending_travel.take() {
                println!("transition: the movies before it are over: to {}", destination.module);
                self.go_to(&destination);
            }
            return;
        }
        let shift = self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight);
        let pad = self.poll_pad();
        // Paused by the player (Space, the automatic pauses, a box's SetPausedByCombat: one state, the server's pause
        // state 2) or by the focus.
        // Clear Space-pause / combat auto-pause whenever a conversation, cutscene dialog, or
        // turret minigame is up; otherwise `paused` halts `sim.frame` and `minigame_frame` while
        // dialogue/minigame swallows Space (minigames use their own Escape/Start `minigame_paused`).
        if self.paused && self.overlay.as_ref().is_some_and(|o| o.in_conversation() || o.input_class() == crate::gamepad::Class::MiniGame) {
            self.paused = false;
        }
        if let Some(o) = self.overlay.as_mut() {
            o.pause_state(self.paused, self.focus_paused);
        }
        let menu_open = self.playtest.as_ref().is_some_and(|p| p.menu_open());
        let sticks_captured = self.playtest.as_ref().is_some_and(|p| p.captures_sticks());
        let paused = self.paused || self.focus_paused || menu_open || self.overlay.as_ref().is_some_and(|o| o.holds_pause());
        if !paused
            && let Some(world) = self.world.as_mut()
        {
            world(dt, &mut self.scene);
        }
        // The options screens or a conversation may have changed what mouse look is.
        self.update_look();
        // The overlay (the HUD and the conversation window) runs its simulation first and may
        // take the keys and the camera.
        let framed = match self.overlay.as_mut() {
            Some(o) => o.frame(dt, &mut self.scene, self.play.as_mut(), paused),
            None => Framed::default(),
        };
        if let Some(g) = framed.gamma {
            self.options.gamma = g;
        }
        if let Some(on) = framed.glow {
            self.options.glow = on;
        }
        // The standalone input layer's frame: the pad's state, then GetEvents for the class the client would ask for (the
        // GUI's while the overlay has the input, else the play class).
        if let Some(exo) = self.exo.as_mut() {
            exo.pad(self.pad.as_ref().map(|_| crate::exo_backend::PadSnapshot::from(&self.pad_last)));
            exo.frame(if framed.captured { 2 } else { 0 });
        }
        if let Some(on) = framed.soft_shadows {
            println!("soft shadows: {}", if on { "on" } else { "off" });
            self.options.soft_shadows = on;
        }
        if self.overlay.as_mut().is_some_and(|o| o.take_pause_toggle()) {
            // A box's or a script's pause request carried out (TogglePauseRequest): the same pause Space toggles.
            self.paused = !self.paused;
            println!("pause: the game {} (a box's or a script's SetPausedByCombat, toggled at the client frame)", if self.paused { "paused" } else { "goes on" });
        }
        if framed.pause && !self.paused {
            // The game's automatic pause (SetAutoPaused): Space unpauses.
            self.paused = true;
        }
        if let Some(play) = self.play.as_mut().filter(|p| p.driving) {
            let captured = framed.captured || sticks_captured;
            let held = |key: KeyCode| if !captured && self.keys.contains(&key) { 1.0 } else { 0.0 };
            // W/S and Z/C are the drive's UpDown and LeftRight; A/D the camera's rotate keys;
            // the right button held, mouse look.
            let mut input = Vec2::new(held(KeyCode::KeyC) - held(KeyCode::KeyZ), held(KeyCode::KeyW) - held(KeyCode::KeyS));
            let keyed = input != Vec2::ZERO;
            // The pad's left stick drives as the keys do (its right stick turns the camera below); a keyed drive wins.
            if !keyed && !captured {
                input = Vec2::new(pad.drive.0, pad.drive.1);
            }
            // ProcessInput's both buttons: mouse look and the left button held push the drive forward.
            let (look, left) = (self.looking && !captured, self.left_held && !captured);
            let forward = crate::input::mouse_drive(input.y, look, left);
            // The rule took the drive (not when S pushes backward).
            let driving = look && left && forward == 1.0;
            if driving != self.mouse_driving {
                self.mouse_driving = driving;
                println!("{}", crate::input::mouse_drive_line(driving));
            }
            if driving && !keyed {
                // Prevent controller left-stick drift from pulling sideways during double-mouse-button forward drive.
                input.x = 0.0;
            }
            input.y = forward;
            let mouse = std::mem::take(&mut self.mouse);
            // Vertical tilt in StickCamera::orientation multiplies `tilt` by `tilt_rate (100) * dt`;
            // divide raw mouse-pixel delta by `100 * dt` so mouse tilt is frame-rate independent.
            let mouse_tilt = mouse.y * (MOUSE_LOOK_DEGREES * 0.35) / (100.0 * dt.max(1.0 / 240.0));
            play.follow_input = FollowInput {
                mouse_look: self.looking && !captured,
                turn: if captured { 0.0 } else { mouse.x * MOUSE_LOOK_DEGREES },
                tilt: if captured { 0.0 } else { mouse_tilt - pad.look.1 * PAD_TILT_DEGREES },
                axis: held(KeyCode::KeyD) - held(KeyCode::KeyA) + if captured { 0.0 } else { pad.look.0 },
                // The overlay's frame put the combat target where it stands.
                target_position: play.follow_input.target_position,
            };
            let walking = shift || pad.walk;
            let raw_input = self.overlay.as_mut().map_or(input, |o| Vec2::from(o.drive_input(input.into(), dt)));
            let input = match self.playtest.as_mut() {
                Some(pt) => pt.pre_play_frame(dt, paused, raw_input, walking, &mut self.scene, play),
                None => raw_input,
            };
            let server = self.overlay.as_deref().and_then(|o| o.walking_area());
            play.view_override = framed.camera.clone();
            let destination = play.frame(&mut self.scene, input, walking, dt, !paused, server).or_else(|| self.overlay.as_mut().and_then(|o| o.transition()));
            if let Some(pt) = self.playtest.as_mut()
                && let Some(suffix) = pt.post_play_frame(dt, paused, raw_input, &mut self.scene, play, self.pad.as_deref_mut())
                && suffix != self.playtest_title
            {
                self.playtest_title = suffix;
                if let Some(a) = &self.active {
                    a.window.set_title(&format!("{}{}", self.title, self.playtest_title));
                }
            }
            self.camera = match framed.camera {
                Some(c) => Camera { near: self.camera.near, far: self.camera.far, ..c },
                None => play.camera(&play_like(&self.camera, self.play_fov)),
            };
            if let Some(o) = self.overlay.as_mut() {
                o.sync_hud(&self.scene, &self.camera, self.play.as_ref());
            }
            if let Some(destination) = destination {
                if self.overlay.as_ref().is_some_and(|o| o.movies_pending()) {
                    println!("transition: to {} once the movies asked before it are over", destination.module);
                    self.pending_travel = Some(destination);
                } else {
                    self.go_to(&destination);
                }
            }
            return;
        }
        let speed = if shift { 20.0 } else { 5.0 };
        let (forward, right) = (self.camera.forward(), self.camera.right());
        let mut motion = glam::Vec3::ZERO;
        for (key, dir) in [
            (KeyCode::KeyW, forward),
            (KeyCode::KeyS, -forward),
            (KeyCode::KeyD, right),
            (KeyCode::KeyA, -right),
            (KeyCode::KeyE, glam::Vec3::Z),
            (KeyCode::KeyQ, -glam::Vec3::Z),
        ] {
            if self.keys.contains(&key) {
                motion += dir;
            }
        }
        self.camera.position += motion * speed * dt;
        if !paused {
            self.scene.client_frame(dt);
            let t = self.scene.time + dt;
            self.scene.set_view(self.camera.position, self.camera.orientation());
            self.scene.update(t);
        }
    }
}

/// What the focus functions call, in the viewer: the server's pause state 2 is `focus_paused`; the
/// input needs no switch (winit sends none to a window without the focus); the gamma is the
/// brightness pass's, which keeps its value. The sound engine's focus requests ( 5 and 6
/// tsl-audio's `SoundSystem::pause_request`) are not reached from here: logged.
struct ViewerFocus<'a> {
    paused: &'a mut bool,
    gamma: f32,
}

impl crate::focus::Host for ViewerFocus<'_> {
    fn sound(&mut self) -> bool {
        false
    }
    fn sound_focus(&mut self, _code: u32, _arg: u32) {}
    fn server(&mut self) -> bool {
        true
    }
    fn get_pause_state(&mut self, _kind: u32) -> u32 {
        *self.paused as u32
    }
    fn set_pause_state(&mut self, _kind: u32, on: u32) {
        *self.paused = on != 0;
        println!("focus: the game {} (the server's pause state 2)", if on != 0 { "paused, the window in the background" } else { "goes on, the window in front" });
    }
    fn set_input_active(&mut self, on: u32, _b: u32) {
        println!("focus: input {}", if on != 0 { "on" } else { "off" });
    }
    fn gamma(&mut self) -> f32 {
        self.gamma
    }
    fn set_gamma(&mut self, _gamma: f32) {}
}

/// The right stick's tilt: degrees per frame at full deflection (the mouse's own unit is the viewer's).
const PAD_TILT_DEGREES: f32 = 1.5;

/// What the pad gives one frame of the viewer.
#[derive(Clone, Copy, Debug, Default)]
struct PadStep {
    /// The left stick as the keys' drive.
    drive: (f32, f32),
    /// The right stick's turn and tilt.
    look: (f32, f32),
    /// Left stick pushed less than all the way: walk (the keys' Shift).
    walk: bool,
}

impl Viewer {
    /// The controller once a frame: its sticks, and each pressed button as the key the game's menu key of that button
    /// is (gamepad::menu_events for the play class, then the key the viewer has for the event): A the default action
    /// (R), X the next party member (Tab), the shoulders the targets (Q, E), Start the pause (Space), the left stick's
    /// click the flourish (X), the right stick's click the free look (Caps Lock), Back the options (Esc, only when the
    /// overlay takes it). B, Y and the hat need the HUD's pad focus (gamepad_menu.rs HudFocus), which the viewer's HUD does
    /// not drive yet.
    fn poll_pad(&mut self) -> PadStep {
        use crate::gamepad::{self, Class};
        let Some(pad) = self.pad.as_mut() else {
            if let Some(pt) = self.playtest.as_mut() {
                pt.on_pad("", None, None, &mut self.scene, self.play.as_mut());
            }
            return PadStep::default();
        };
        let pad_name = pad.name();
        let pad_ids = pad.ids();
        let Some(frame) = pad.poll() else {
            self.pad_last = gamepad::PadFrame::default();
            self.pad_triggers_down = (false, false);
            if let Some(pt) = self.playtest.as_mut() {
                pt.on_pad(&pad_name, pad_ids, None, &mut self.scene, self.play.as_mut());
            }
            return PadStep::default();
        };
        let consumed = self.playtest.as_mut().is_some_and(|pt| pt.on_pad(&pad_name, pad_ids, Some(&frame), &mut self.scene, self.play.as_mut()));
        let records = gamepad::diff(&self.pad_last, &frame);
        self.pad_last = frame;
        let (next_triggers, (lt_pressed, rt_pressed)) = step_triggers(self.pad_triggers_down, frame.triggers);
        self.pad_triggers_down = next_triggers;
        if self.loading_waiting() {
            let confirmed = records.iter().any(|r| {
                r.value == 1
                    && (r.control == 0x30 + gamepad::button::A || r.control == 0x30 + gamepad::button::START)
            });
            if confirmed {
                self.confirm_loading_screen();
            }
            return PadStep::default();
        }
        if consumed {
            if self.playtest.as_ref().is_some_and(|pt| pt.captures_sticks()) {
                return PadStep::default();
            }
            let drive = gamepad::drive_input(&frame);
            return PadStep { drive, look: gamepad::look_input(&frame), walk: drive != (0.0, 0.0) && (drive.0.abs() < 0.75 && drive.1.abs() < 0.75) };
        }
        let class = self.overlay.as_deref().map_or(Class::Play, |o| o.input_class());
        for event in gamepad::menu_events(class, &records, false) {
            let key = match class {
                Class::Gui | Class::Dialog => match event {
                    0x27 => KeyCode::Enter,
                    0x28 | 0x2d | 0x2e => KeyCode::Escape,
                    0x29 => KeyCode::KeyX,
                    0x2a => KeyCode::Tab,
                    0x2f => KeyCode::ArrowLeft,
                    0x30 => KeyCode::ArrowRight,
                    0x31 => KeyCode::ArrowUp,
                    0x32 => KeyCode::ArrowDown,
                    0x35 => KeyCode::KeyQ,
                    0x36 => KeyCode::KeyE,
                    _ => continue,
                },
                Class::MiniGame => match event {
                    // 0xd9 (A / MGshoot) and 0x16 (B / fire) shoot; 0xfd (Start / PauseMinigame) pauses.
                    0xd9 | 0x16 => KeyCode::Space,
                    0xfd => KeyCode::Escape,
                    _ => continue,
                },
                _ => {
                    if matches!(event, 0x27 | 0x28 | 0x2f | 0x30 | 0x31 | 0x32)
                        && self.overlay.as_mut().is_some_and(|o| o.pad_hud_event(event))
                    {
                        continue;
                    }
                    match event {
                        0x27 => KeyCode::KeyR,
                        0x28 => KeyCode::KeyF,
                        0x29 => {
                            if let Some(o) = self.overlay.as_mut() {
                                o.switch_party(true);
                            }
                            continue;
                        }
                        0x2a => KeyCode::KeyV,
                        0xcc => KeyCode::KeyQ,
                        0xcd => KeyCode::KeyE,
                        0xe0 => KeyCode::Space,
                        0xf2 => KeyCode::KeyX,
                        1 => KeyCode::CapsLock,
                        0xb => KeyCode::Escape,
                        _ => continue,
                    }
                }
            };
            if let Some(o) = self.overlay.as_mut() {
                // Down and up, as one tap of the key.
                if o.key(key, true, &self.scene, self.play.as_mut()) {
                    o.key(key, false, &self.scene, self.play.as_mut());
                }
            }
        }
        if class == Class::Play {
            if rt_pressed
                && let Some(o) = self.overlay.as_mut()
            {
                o.switch_party(true);
            }
            if lt_pressed
                && let Some(o) = self.overlay.as_mut()
            {
                o.switch_party(false);
            }
        } else if class == Class::MiniGame {
            if let Some(o) = self.overlay.as_mut() {
                let stick = if frame.left != (0.0, 0.0) { frame.left } else { frame.right };
                o.minigame_pad_stick(stick);
                if rt_pressed && o.key(KeyCode::Space, true, &self.scene, self.play.as_mut()) {
                    o.key(KeyCode::Space, false, &self.scene, self.play.as_mut());
                }
            }
        }
        if matches!(class, Class::Gui | Class::Dialog) {
            let (lx, ly) = frame.left;
            let nx = if lx > 0.55 {
                1
            } else if lx < -0.55 {
                -1
            } else if lx.abs() < 0.35 {
                0
            } else {
                self.pad_stick_dir.0
            };
            let ny = if ly > 0.55 {
                1
            } else if ly < -0.55 {
                -1
            } else if ly.abs() < 0.35 {
                0
            } else {
                self.pad_stick_dir.1
            };
            let prev = self.pad_stick_dir;
            self.pad_stick_dir = (nx, ny);
            let mut stick_keys = Vec::new();
            if nx != 0 && nx != prev.0 {
                stick_keys.push(if nx < 0 { KeyCode::ArrowLeft } else { KeyCode::ArrowRight });
            }
            if ny != 0 && ny != prev.1 {
                stick_keys.push(if ny > 0 { KeyCode::ArrowUp } else { KeyCode::ArrowDown });
            }
            for key in stick_keys {
                if let Some(o) = self.overlay.as_mut() {
                    if o.key(key, true, &self.scene, self.play.as_mut()) {
                        o.key(key, false, &self.scene, self.play.as_mut());
                    }
                }
            }
        } else {
            self.pad_stick_dir = (0, 0);
        }
        let drive = gamepad::drive_input(&frame);
        PadStep { drive, look: gamepad::look_input(&frame), walk: drive != (0.0, 0.0) && (drive.0.abs() < 0.75 && drive.1.abs() < 0.75) }
    }

    /// What the overlay asked this frame: a slot loaded in place of the scene, or the game
    /// written into one (with the scene's picture taken first, without the GUI).
    fn requests(&mut self) {
        if let Some(o) = self.overlay.as_mut() {
            if let Some(cursor) = o.window_cursor() {
                self.cursor_pending = Some(cursor);
            }
            // CExoInput::SetMousePos (a minigame's frame): the cursor back at the middle of the window (not while the window is
            // in the background: the OS cursor is not the game's then).
            if let (Some((x, y)), Some(a)) = (o.cursor_warp(), &self.active)
                && a.window.has_focus()
            {
                let _ = a.window.set_cursor_position(winit::dpi::PhysicalPosition::new(f64::from(x), f64::from(y)));
            }
            if let Some(warp) = o.screen_cursor_warp() {
                self.warp_pending = Some(warp);
            }
            if let Some(r) = o.renderer_restart() {
                self.vsync = r.vsync;
                if let Some(a) = &mut self.active {
                    // ReInitAurora: the swap chain follows V-Sync at once.
                    a.config.present_mode = if r.vsync { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync };
                    if !self.minimized && !a.gpu.is_device_lost() {
                        a.surface.configure(&a.gpu.device, &a.config);
                    }
                    println!("window: v-sync {}", if r.vsync { "on" } else { "off" });
                }
            }
            if let Some(d) = o.display_change() {
                self.options.width = d.width;
                self.options.height = d.height;
                if let Some(a) = &self.active {
                    // : the window takes the mode's size (the surface follows the Resized event).
                    let _ = a.window.request_inner_size(winit::dpi::PhysicalSize::new(d.width, d.height));
                }
                println!("window: display {}x{} @ {} Hz", d.width, d.height, d.refresh);
            }
        }
        while let Some(request) = self.overlay.as_mut().and_then(|o| o.request()) {
            match request {
                Request::Load(dir) => self.load_slot(&dir),
                Request::Save(save) => self.save_now(save),
                Request::MainMenu => {
                    println!("window: the main menu was asked for (the game over's Main Menu): the game's window closes and its process ends with the main menu's exit code; the menu process that started it (gui.rs) shows the main menu again (a game started on its own just ends)");
                    self.leave_to_menu = true;
                    LEFT_TO_MENU.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
        }
        if let Some(req) = self.overlay.as_mut().and_then(|o| o.take_script_autosave()) {
            self.autosave_now(req);
        }
    }

    /// Writes `000001 - AUTOSAVE` (triggered by NWScript `DoSinglePlayerAutoSave`) without
    /// disturbing the session's loaded save directory.
    fn autosave_now(&mut self, request: SaveRequest) {
        if self.save_slot.is_none() || self.play.is_none() {
            return;
        }
        let shot = if let Some(a) = self.active.as_mut() {
            let mut options = self.options.clone();
            options.width = a.config.width;
            options.height = a.config.height;
            a.gpu
                .render_rgba(&self.scene, &self.camera, &options, &mut |_, _, _, _| {})
                .map(|rgba| crate::snapshot::screen_tga(&rgba, options.width as usize, options.height as usize))
        } else {
            Ok(crate::snapshot::screen_tga(&vec![0u8; 64 * 64 * 4], 64, 64))
        };
        if let Some(o) = self.overlay.as_mut() {
            o.sync_before_save();
        }
        let server = self.overlay.as_ref().and_then(|o| o.server());
        let (Some(write), Some(play)) = (self.save_slot.as_mut(), self.play.as_ref()) else { return };
        let result = shot.and_then(|tga| write(&request, play, server, tga));
        match &result {
            Ok(line) => println!("autosave: {line}"),
            Err(e) => eprintln!("autosave: {e}"),
        }
        if let Some(o) = self.overlay.as_mut() {
            o.autosaved(&result);
        }
    }

    fn load_slot(&mut self, dir: &std::path::Path) {
        if self.load_save.is_none() {
            eprintln!("load: no way to load {} here (start with --save SAVEDIR --play)", dir.display());
            return;
        }
        // : ShowLoadScreen(1, 1, 0) for the module the slot is in, the bar at 0.
        let module = tsl_formats::save::Save::open(dir).ok().and_then(|s| s.info.map(|i| i.last_module.to_ascii_lowercase())).unwrap_or_default();
        if let Some(prep) = self.prepare_load_sound.as_mut() {
            prep();
        }
        if let Some(o) = self.overlay.as_mut() {
            o.loading(crate::overlay::Loading::Show { module: &module, saving: false });
            o.loading(crate::overlay::Loading::Bar(0));
        }
        self.present_loading();
        let Some(load) = self.load_save.as_mut() else { return };
        let result = load(dir);
        if let Some(o) = self.overlay.as_mut() {
            o.loading(crate::overlay::Loading::Hide);
        }
        match result {
            Ok(mut loaded) => {
                let arrival = loaded.arrival;
                self.paused = false;
                self.world = None;
                self.scene = arrival.scene;
                self.options.clear = self.scene.lighting.fog_colour;
                self.camera.fov = arrival.fov;
                self.play_fov = arrival.fov;
                self.camera = arrival.play.camera(&self.camera);
                self.play = Some(arrival.play);
                self.title = arrival.title;
                if let Some(a) = &mut self.active {
                    a.gpu.load_scene(&self.scene);
                    a.window.set_title(&self.title);
                }
                // Switch area audio immediately so destination music plays continuously through
                // `Loading::Ready` and continues seamlessly after confirming (never resetting on A press).
                if let Some(enter) = self.enter_sound.as_mut() {
                    enter(&module);
                }
                if loaded.overlay.wait_on_load_screen() {
                    loaded.overlay.loading(crate::overlay::Loading::Show { module: &module, saving: false });
                    loaded.overlay.loading(crate::overlay::Loading::Ready);
                    self.loading_click_down = false;
                    self.keys.clear();
                    self.left_held = false;
                    self.overlay = Some(loaded.overlay);
                    self.present_loading();
                    self.last = Instant::now();
                } else {
                    loaded.overlay.loading(crate::overlay::Loading::Resume);
                    self.overlay = Some(loaded.overlay);
                }
            }
            Err(e) => {
                eprintln!("load: {e}");
                if let Some(o) = self.overlay.as_mut() {
                    o.saved(&Err(e));
                }
            }
        }
    }

    /// The scene as Screen.tga (the camera's picture without the GUI, 256 x 256), then the game
    /// written through `save_slot`.
    fn save_now(&mut self, request: SaveRequest) {
        let (Some(_), Some(_), Some(a)) = (self.save_slot.as_ref(), self.play.as_ref(), self.active.as_mut()) else {
            eprintln!("save: no way to save here (start with --save SAVEDIR --play)");
            return;
        };
        let mut options = self.options.clone();
        options.width = a.config.width;
        options.height = a.config.height;
        // The picture first (DoSaveGameScreenShot), then ShowLoadScreen(0, 1, 1) with
        // "Saving" and the bar from 0 to 100 (hint flag 0).
        let shot = a.gpu.render_rgba(&self.scene, &self.camera, &options, &mut |_, _, _, _| {}).map(|rgba| crate::snapshot::screen_tga(&rgba, options.width as usize, options.height as usize));
        if let Some(o) = self.overlay.as_mut() {
            o.loading(crate::overlay::Loading::Show { module: "", saving: true });
            o.loading(crate::overlay::Loading::Bar(crate::overlay::SAVE_BAR_START));
        }
        self.present_loading();
        if let Some(o) = self.overlay.as_mut() {
            o.sync_before_save();
        }
        let server = self.overlay.as_ref().and_then(|o| o.server());
        let (Some(write), Some(play)) = (self.save_slot.as_mut(), self.play.as_ref()) else { return };
        let result = shot.and_then(|tga| write(&request, play, server, tga));
        if let Some(o) = self.overlay.as_mut() {
            o.loading(crate::overlay::Loading::Bar(crate::overlay::SAVE_BAR_END));
        }
        self.present_loading();
        match &result {
            Ok(line) => println!("{line}"),
            Err(e) => eprintln!("save: {e}"),
        }
        if let Some(o) = self.overlay.as_mut() {
            o.loading(crate::overlay::Loading::Hide);
            o.saved(&result);
        }
    }

    fn init_gpu(&mut self, window: Arc<Window>) -> Result<(), String> {
        self.instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = self.instance.create_surface(window.clone()).map_err(|e| e.to_string())?;
        let mut gpu = pollster::block_on(Gpu::new(&self.instance, Some(&surface), self.options.samples))?;
        println!("GPU: {} ({:?})", gpu.adapter_info.name, gpu.adapter_info.backend);
        self.options.glow = gpu.initialize_frame_buffer_modifications(self.options.glow);
        if !self.redeemed_models.is_empty() {
            gpu.set_redeemed_models(&self.redeemed_models);
        }
        gpu.load_scene(&self.scene);
        let size = window.inner_size();
        self.minimized = size.width == 0 || size.height == 0;
        let format = crate::gpu::choose_surface_format(&surface, &gpu.adapter);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: if self.vsync { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync },
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        if !self.minimized {
            surface.configure(&gpu.device, &config);
            if let Some(o) = self.overlay.as_mut() {
                o.resized((config.width, config.height));
            }
        }
        self.active = Some(Active { window, surface, config, gpu });
        self.gpu_retry_at = None;
        Ok(())
    }

    /// Detects GPU device loss (e.g., live graphics driver update / TDR reset) and recreates the
    /// wgpu Instance, Surface, and Gpu in place so gameplay continues without crashing.
    fn ensure_gpu(&mut self) -> bool {
        if self.active.as_ref().is_some_and(|a| a.gpu.is_device_lost()) {
            eprintln!("gpu: device lost (driver update or reset); recreating renderer...");
            self.active = None;
            self.gpu_retry_at = Some(Instant::now());
        }
        if self.active.is_none()
            && let Some(window) = self.window.clone()
        {
            if self.gpu_retry_at.is_some_and(|t| Instant::now() < t) {
                return false;
            }
            match self.init_gpu(window) {
                Ok(()) => {
                    println!("gpu: renderer recreated cleanly");
                    self.last = Instant::now();
                }
                Err(e) => {
                    eprintln!("gpu: recovery pending: {e}");
                    self.gpu_retry_at = Some(Instant::now() + std::time::Duration::from_millis(250));
                    return false;
                }
            }
        }
        self.active.is_some() && !self.minimized
    }

    fn acquire_frame(a: &mut Active, minimized: bool) -> Option<wgpu::SurfaceTexture> {
        if minimized || a.gpu.is_device_lost() {
            return None;
        }
        match a.surface.get_current_texture() {
            Ok(f) => Some(f),
            Err(wgpu::SurfaceError::Outdated) => {
                let size = a.window.inner_size();
                if size.width > 0 && size.height > 0 {
                    a.config.width = size.width;
                    a.config.height = size.height;
                    a.surface.configure(&a.gpu.device, &a.config);
                }
                None
            }
            Err(wgpu::SurfaceError::Timeout) => None,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::OutOfMemory | wgpu::SurfaceError::Other) => {
                a.gpu.mark_device_lost();
                None
            }
        }
    }

    /// A transition going: the destination module loaded (`load_module`) in place of this one.
    /// One frame of the loading screen: the overlay alone over black (UpdateScreen's frame
    /// between the load's stages).
    fn present_loading(&mut self) {
        if !self.ensure_gpu() {
            return;
        }
        let minimized = self.minimized;
        let (Some(o), Some(a)) = (self.overlay.as_mut(), self.active.as_mut()) else { return };
        if !o.loading_up() {
            return;
        }
        let Some(frame) = Self::acquire_frame(a, minimized) else { return };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = a.gpu.device.create_command_encoder(&Default::default());
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("loading screen clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        }));
        a.gpu.queue.submit([encoder.finish()]);
        o.draw(&a.gpu.device, &a.gpu.queue, &view, a.config.format, (a.config.width, a.config.height), 1.0);
        frame.present();
    }

    fn go_to(&mut self, destination: &tsl_sim::transition::Destination) {
        self.pending_travel = None;
        if self.load_module.is_none() || self.play.is_none() {
            return;
        }
        // ShowLoadScreen, and LoadModule's bar (steps 0 + 1) before the module's load.
        if let Some(prep) = self.prepare_load_sound.as_mut() {
            prep();
        }
        if let Some(o) = self.overlay.as_mut() {
            o.loading(crate::overlay::Loading::Show { module: &destination.module, saving: false });
            o.loading(crate::overlay::Loading::Bar(30));
        }
        self.present_loading();
        let (Some(load), Some(play)) = (self.load_module.as_mut(), self.play.as_ref()) else { return };
        let result = load(destination, play);
        // The bar's last value before HideLoadScreen.
        if let Some(o) = self.overlay.as_mut() {
            o.loading(crate::overlay::Loading::Bar(99));
        }
        self.present_loading();
        let mut arrived = false;
        match result {
            Ok(arrival) => {
                arrived = true;
                // The world ran the module left behind.
                self.world = None;
                self.scene = arrival.scene;
                self.options.clear = self.scene.lighting.fog_colour;
                self.camera.fov = arrival.fov;
                self.play_fov = arrival.fov;
                self.camera = arrival.play.camera(&self.camera);
                self.play = Some(arrival.play);
                self.title = arrival.title;
                if let (Some(o), Some(p)) = (self.overlay.as_mut(), self.play.as_ref()) {
                    o.set_fov(arrival.fov);
                    o.travelled_at(&destination.module, &destination.tag, &self.scene, p);
                }
                if let Some(o) = self.overlay.as_mut() {
                    o.finish_load(&mut self.scene, self.play.as_mut());
                }
                if let Some(p) = self.play.as_ref() {
                    self.camera = p.camera(&self.camera);
                }
                if let (Some(pt), Some(p)) = (self.playtest.as_mut(), self.play.as_mut()) {
                    pt.on_module_loaded(&mut self.scene, p);
                }
                self.ensure_gpu();
                if let Some(a) = &mut self.active {
                    a.gpu.load_scene(&self.scene);
                    a.window.set_title(&self.title);
                }
                // Automatic transition autosave (`000001 - AUTOSAVE`, slot 1) while the loading
                // screen is up and the destination scene is populated.
                if self.save_slot.is_some()
                    && let Some(req) = self.overlay.as_mut().and_then(|o| o.autosave_request(&destination.module))
                {
                    let shot = if let Some(a) = self.active.as_mut() {
                        let mut options = self.options.clone();
                        options.width = a.config.width;
                        options.height = a.config.height;
                        a.gpu
                            .render_rgba(&self.scene, &self.camera, &options, &mut |_, _, _, _| {})
                            .map(|rgba| crate::snapshot::screen_tga(&rgba, options.width as usize, options.height as usize))
                    } else {
                        Ok(crate::snapshot::screen_tga(&vec![0u8; 64 * 64 * 4], 64, 64))
                    };
                    if let Some(o) = self.overlay.as_mut() {
                        o.sync_before_save();
                    }
                    let server = self.overlay.as_ref().and_then(|o| o.server());
                    if let (Some(write), Some(play)) = (self.save_slot.as_mut(), self.play.as_ref()) {
                        let res = shot.and_then(|tga| write(&req, play, server, tga));
                        match &res {
                            Ok(line) => println!("autosave: {line}"),
                            Err(e) => eprintln!("autosave: {e}"),
                        }
                        if let Some(o) = self.overlay.as_mut() {
                            o.autosaved(&res);
                        }
                    }
                }
            }
            Err(e) => eprintln!("transition to {}: {e}", destination.module),
        }
        if arrived
            && let Some(enter) = self.enter_sound.as_mut()
        {
            enter(&destination.module);
        }
        if arrived && self.overlay.as_deref().is_some_and(|o| o.wait_on_load_screen()) {
            self.loading_click_down = false;
            self.keys.clear();
            self.left_held = false;
            if let Some(o) = self.overlay.as_mut() {
                o.loading(crate::overlay::Loading::Ready);
            }
            self.present_loading();
            self.last = Instant::now();
        } else {
            if let Some(o) = self.overlay.as_mut() {
                o.loading(crate::overlay::Loading::Hide);
            }
        }
    }
}

impl ApplicationHandler for Viewer {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.active.is_some() || self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title(&self.title)
            .with_inner_size(winit::dpi::PhysicalSize::new(self.options.width, self.options.height));
        let window = match event_loop.create_window(attributes) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("error: {e}");
                event_loop.exit();
                return;
            }
        };
        self.window = Some(window.clone());
        if let Err(e) = self.init_gpu(window) {
            eprintln!("error: {e}");
            event_loop.exit();
            return;
        }
        self.last = Instant::now();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let Some(exo) = self.exo.as_mut() {
            exo.window_event(&event);
        }
        match event {
            WindowEvent::CloseRequested => {
                if let Some(t) = self.takeover.as_mut() {
                    t.cancel_all("window closed");
                }
                event_loop.exit()
            }
            WindowEvent::Focused(gained) => {
                if !gained {
                    // Always drop held keys, mouse-look and stale hover state when losing OS focus,
                    // even when PauseOnFocusLoss is off, so returning to the window never clicks through or sticks.
                    self.keys.clear();
                    self.left_held = false;
                    self.look_raw = false;
                    self.mouse = Vec2::ZERO;
                    self.update_look();
                    if let Some(o) = self.overlay.as_mut() {
                        o.focus_lost();
                    }
                }
                if let Some(t) = self.takeover.as_mut() {
                    t.focus(gained);
                }
                self.focus_changed(gained);
            }
            WindowEvent::CursorLeft { .. } => {
                if let Some(o) = self.overlay.as_mut() {
                    o.cursor_left();
                }
            }
            WindowEvent::Resized(size) => {
                self.minimized = size.width == 0 || size.height == 0;
                if !self.minimized {
                    if let Some(a) = &mut self.active
                        && !a.gpu.is_device_lost()
                    {
                        a.config.width = size.width;
                        a.config.height = size.height;
                        a.surface.configure(&a.gpu.device, &a.config);
                    }
                    if let Some(o) = self.overlay.as_mut() {
                        o.resized((size.width, size.height));
                    }
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } if self.loading_waiting() => {
                self.left_held = false;
                if state == ElementState::Pressed {
                    self.loading_click_down = true;
                } else if std::mem::take(&mut self.loading_click_down) {
                    self.confirm_loading_screen();
                }
            }
            WindowEvent::KeyboardInput { ref event, .. } if self.loading_waiting() => {
                if event.state == ElementState::Pressed
                    && !event.repeat
                    && let PhysicalKey::Code(KeyCode::Space | KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::KeyA) = event.physical_key
                {
                    self.confirm_loading_screen();
                }
            }
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::CursorMoved { .. } if self.loading_waiting() => {}
            WindowEvent::MouseInput { state, button: MouseButton::Right, .. } => {
                let pressed = state == ElementState::Pressed;
                let consumed = self.playtest.as_mut().is_some_and(|pt| pt.on_mouse_button(MouseButton::Right, pressed, self.looking, &mut self.scene, self.play.as_mut()));
                if consumed {
                    self.look_raw = false;
                    self.update_look();
                    return;
                }
                // / : = 1 / 0 (only when not captured by a modal menu/dialog).
                let overlay_gui = self.overlay.as_deref().is_some_and(|o| matches!(o.input_class(), crate::gamepad::Class::Gui | crate::gamepad::Class::Dialog));
                self.look_raw = pressed && !overlay_gui;
                self.update_look();
                if let Some(o) = self.overlay.as_mut() {
                    o.right_button(pressed);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let window = self.active.as_ref().map_or((self.options.width, self.options.height), |a| (a.config.width, a.config.height));
                if let Some(pt) = self.playtest.as_mut() {
                    pt.on_mouse_move(position.x as f32, position.y as f32, window);
                }
                if let Some(o) = self.overlay.as_mut() {
                    o.mouse_move(position.x as f32, position.y as f32, window);
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } if self.takeover.is_some() => {
                self.left_held = false;
                if state == ElementState::Released
                    && let Some(t) = self.takeover.as_mut()
                {
                    t.cancel("left button");
                }
            }
            WindowEvent::KeyboardInput { ref event, .. } if self.takeover.is_some() => {
                if event.state == ElementState::Pressed
                    && let Some(t) = self.takeover.as_mut()
                {
                    if event.physical_key == PhysicalKey::Code(KeyCode::Escape) {
                        t.cancel("Esc");
                    } else if let PhysicalKey::Code(code) = event.physical_key
                        && let Some(e) = crate::overlay::cancel_event_of(code)
                    {
                        t.input_event(e);
                    }
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Middle, .. } => {
                let pressed = state == ElementState::Pressed;
                if let Some(pt) = self.playtest.as_mut() {
                    pt.on_mouse_button(MouseButton::Middle, pressed, self.looking, &mut self.scene, self.play.as_mut());
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let pressed = state == ElementState::Pressed;
                if self.playtest.as_ref().is_some_and(|pt| pt.menu_open()) {
                    if let Some(pt) = self.playtest.as_mut() {
                        pt.on_mouse_button(MouseButton::Left, pressed, self.looking, &mut self.scene, self.play.as_mut());
                    }
                    self.left_held = false;
                    return;
                }
                let overlay_gui = self.overlay.as_deref().is_some_and(|o| matches!(o.input_class(), crate::gamepad::Class::Gui | crate::gamepad::Class::Dialog));
                self.left_held = pressed && !overlay_gui;
                let taken = self.overlay.as_mut().is_some_and(|o| o.mouse_button(pressed, &self.scene, &self.camera, self.play.as_mut()));
                if !taken
                    && let Some(pt) = self.playtest.as_mut()
                {
                    pt.on_mouse_button(MouseButton::Left, pressed, self.looking, &mut self.scene, self.play.as_mut());
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some(o) = self.overlay.as_mut() {
                    let up = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y > 0.0,
                        MouseScrollDelta::PixelDelta(p) => p.y > 0.0,
                    };
                    o.wheel(up);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else { return };
                let pressed = event.state == ElementState::Pressed;
                if matches!(code, KeyCode::ControlLeft | KeyCode::ControlRight) && !event.repeat {
                    // Ctrl (keymap.2da's LookAbout, 0xdb / 0xdc): sets
                    // to the key's value, as the right button does.
                    self.look_raw = pressed;
                    self.update_look();
                }
                // The overlay first: a conversation's keys, E on a creature, Tab's target.
                let overlay_gui = self.overlay.as_deref().is_some_and(|o| matches!(o.input_class(), crate::gamepad::Class::Gui | crate::gamepad::Class::Dialog));
                if event.repeat && overlay_gui {
                    return;
                }
                if !event.repeat
                    && let Some(o) = self.overlay.as_mut()
                    && !self.playtest.as_ref().is_some_and(|pt| pt.menu_open())
                    && o.key(code, pressed, &self.scene, self.play.as_mut())
                {
                    if !pressed {
                        self.keys.remove(&code);
                    }
                    // Characters for an edit box (the save game's name).
                    if pressed
                        && let Some(text) = &event.text
                        && !text.chars().any(char::is_control)
                        && let Some(o) = self.overlay.as_mut()
                    {
                        o.text(text);
                    }
                    return;
                }
                let shift = self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight);
                let alt = self.keys.contains(&KeyCode::AltLeft) || self.keys.contains(&KeyCode::AltRight);
                if let Some(pt) = self.playtest.as_mut()
                    && pt.on_key(code, pressed, event.repeat, shift, alt, &mut self.scene, self.play.as_mut())
                {
                    if !pressed {
                        self.keys.remove(&code);
                    }
                    return;
                }
                if pressed {
                    match code {
                        KeyCode::Escape if !event.repeat => event_loop.exit(),
                        KeyCode::KeyP if !event.repeat => println!("--camera {}", self.camera.describe()),
                        KeyCode::Space if !event.repeat => self.paused = !self.paused,
                        KeyCode::KeyE if !event.repeat => {
                            if let Some(play) = self.play.as_mut().filter(|p| p.driving) {
                                // The server's area walked on: its door, by the client's open-door message.
                                let line = if play.world.is_server() { self.overlay.as_mut().and_then(|o| o.use_door_ahead(play)) } else { play.use_door(&mut self.scene) };
                                if let Some(line) = line {
                                    println!("{line}");
                                }
                            }
                        }
                        KeyCode::KeyG if !event.repeat => {
                            if let Some(play) = self.play.as_mut().filter(|p| p.driving) {
                                let ground = play.world.ground(self.overlay.as_deref().and_then(|o| o.walking_area()));
                                let found = Route::to_next_waypoint(ground, &mut play.paths, &play.walker, play.player.pos, &mut play.waypoint);
                                match found {
                                    Some((route, tag, at)) => {
                                        println!("walking to waypoint {tag} at {:.2},{:.2},{:.2}: {} points", at.x, at.y, at.z, route.points.len());
                                        play.route = Some(route);
                                    }
                                    None => println!("no waypoint the pathfinder reaches (G needs the area's objects)"),
                                }
                            }
                        }
                        KeyCode::CapsLock if !event.repeat => {
                            if let Some(play) = self.play.as_mut().filter(|p| p.driving) {
                                println!("{}", play.caps_lock(&self.scene, self.overlay.as_deref().and_then(|o| o.walking_area())));
                            }
                        }
                        KeyCode::Tab | KeyCode::F1 if !event.repeat => {
                            if let Some(play) = &mut self.play {
                                play.driving = !play.driving;
                                println!("{}", if play.driving { "playing (Tab: free camera)" } else { "free camera (Tab: play)" });
                            }
                        }
                        // F4: keymap.2da's Quicksave (0xda); F5 is its QUICKLOAD, the overlay's (play_ui.rs).
                        KeyCode::F4 if !event.repeat && self.quicksave && self.save_slot.is_some() && self.overlay.is_some() => {
                            if let Some(request) = self.overlay.as_mut().and_then(|o| o.quicksave()) {
                                self.save_now(request);
                            }
                        }
                        KeyCode::F4 if !event.repeat => {
                            if let Some(o) = self.overlay.as_mut() {
                                o.sync_before_save();
                            }
                            match (&self.save_game, &self.play) {
                                (Some(save), Some(play)) => match save(play, self.overlay.as_ref().and_then(|o| o.server())) {
                                    Ok(line) => println!("{line}"),
                                    Err(e) => eprintln!("save: {e}"),
                                },
                                _ => println!("F4 saves the game with --save SAVEDIR --play --save-to DIR"),
                            }
                        }
                        KeyCode::F12 if !event.repeat => {
                            if let Some(a) = &mut self.active {
                                self.shots += 1;
                                let path = std::path::PathBuf::from(format!("redemption-{}.png", self.shots));
                                let mut options = self.options.clone();
                                options.width = a.config.width;
                                options.height = a.config.height;
                                let overlay = &mut self.overlay;
                                let playtest = &mut self.playtest;
                                let cam_ref = &self.camera;
                                let mut pass = |device: &wgpu::Device, queue: &wgpu::Queue, view: &wgpu::TextureView, size: (u32, u32)| {
                                    if let Some(o) = overlay.as_mut() {
                                        o.draw(device, queue, view, crate::gpu::COLOUR_FORMAT, size, options.gamma);
                                    }
                                    if let Some(pt) = playtest.as_mut() {
                                        pt.draw(device, queue, view, crate::gpu::COLOUR_FORMAT, size, options.gamma, cam_ref);
                                    }
                                };
                                match a.gpu.screenshot_overlaid(&self.scene, &self.camera, &options, &path, &mut pass) {
                                    Ok(()) => println!("wrote {} (--camera {})", path.display(), self.camera.describe()),
                                    Err(e) => eprintln!("screenshot: {e}"),
                                }
                            }
                        }
                        _ => {}
                    }
                    self.keys.insert(code);
                } else {
                    self.keys.remove(&code);
                }
            }
            WindowEvent::RedrawRequested => {
                if self.loading_waiting() {
                    self.step();
                    if self.loading_waiting() {
                        self.present_loading();
                        return;
                    }
                }
                if self.takeover.is_none()
                    && let Some(o) = self.overlay.as_mut()
                {
                    self.takeover = o.takeover();
                }
                if let Some(t) = self.takeover.as_mut() {
                    let live = t.step();
                    if live {
                        if !self.ensure_gpu() {
                            return;
                        }
                        let minimized = self.minimized;
                        let Some(a) = &mut self.active else { return };
                        let Some(frame) = Self::acquire_frame(a, minimized) else { return };
                        let view = frame.texture.create_view(&Default::default());
                        if let Some(t) = self.takeover.as_mut() {
                            t.draw(&a.gpu.device, &a.gpu.queue, &view, a.config.format, (a.config.width, a.config.height));
                        }
                        frame.present();
                    } else if let Some(t) = self.takeover.take() {
                        let seconds = t.finish();
                        if let Some(o) = self.overlay.as_mut() {
                            o.takeover_done(seconds);
                        }
                        self.last = Instant::now();
                    }
                    return;
                }
                self.step();
                self.requests();
                if self.leave_to_menu {
                    event_loop.exit();
                    return;
                }
                if let Some(f) = &mut self.on_frame {
                    f(&self.scene, &self.camera, self.play.as_ref());
                }
                if !self.ensure_gpu() {
                    return;
                }
                let minimized = self.minimized;
                let Some(a) = &mut self.active else { return };
                let Some(frame) = Self::acquire_frame(a, minimized) else { return };
                let view = frame.texture.create_view(&Default::default());
                let mut options = self.options.clone();
                options.width = a.config.width;
                options.height = a.config.height;
                if let Some(change) = self.overlay.as_mut().and_then(|o| o.video_effect()) {
                    crate::effects::apply_script_effect(&mut a.gpu, change);
                }
                a.gpu.render(&self.scene, &self.camera, &options, &view, a.config.format);
                if let Some(o) = self.overlay.as_mut() {
                    o.draw(&a.gpu.device, &a.gpu.queue, &view, a.config.format, (a.config.width, a.config.height), options.gamma);
                }
                if let Some(pt) = self.playtest.as_mut() {
                    pt.draw(&a.gpu.device, &a.gpu.queue, &view, a.config.format, (a.config.width, a.config.height), options.gamma, &self.camera);
                }
                frame.present();
                self.frames += 1;
                let elapsed = self.fps_since.elapsed().as_secs_f32();
                if elapsed >= 1.0 {
                    a.window.set_title(&format!("{}{} - {:.0} fps", self.title, self.playtest_title, self.frames as f32 / elapsed));
                    self.frames = 0;
                    self.fps_since = Instant::now();
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _event_loop: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        if let (Some(exo), DeviceEvent::MouseMotion { delta }) = (self.exo.as_mut(), &event) {
            exo.mouse_motion(delta.0 as i32, delta.1 as i32);
        }
        if let DeviceEvent::MouseMotion { delta } = event
            && self.looking
        {
            match self.play.as_mut().filter(|p| p.driving) {
                // Mouse look: the travel reaches the follow camera at the next frame.
                Some(_) => self.mouse += Vec2::new(delta.0 as f32, delta.1 as f32),
                None => {
                    self.camera.yaw -= delta.0 as f32 * 0.15;
                    self.camera.pitch = (self.camera.pitch - delta.1 as f32 * 0.15).clamp(-89.0, 89.0);
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let (Some(cursor), Some(a)) = (self.cursor_pending.take(), &self.active) {
            use crate::overlay::WindowCursor;
            // The cursor is held in the window only while the overlay asks for it (a minigame).
            let grab = matches!(cursor, WindowCursor::Grabbed);
            if grab != self.cursor_grabbed {
                let mode = if grab { winit::window::CursorGrabMode::Confined } else { winit::window::CursorGrabMode::None };
                match a.window.set_cursor_grab(mode) {
                    Ok(()) => self.cursor_grabbed = grab,
                    Err(e) => eprintln!("window: cursor grab {mode:?}: {e}"),
                }
            }
            match cursor {
                WindowCursor::Hidden | WindowCursor::Grabbed => a.window.set_cursor_visible(false),
                WindowCursor::Default => {
                    a.window.set_cursor_visible(true);
                    a.window.set_cursor(winit::window::Cursor::Icon(winit::window::CursorIcon::Default));
                }
                WindowCursor::Image(i) => match winit::window::CustomCursor::from_rgba(i.rgba, i.width as u16, i.height as u16, i.hot_x as u16, i.hot_y as u16) {
                    Ok(source) => {
                        a.window.set_cursor_visible(true);
                        a.window.set_cursor(winit::window::Cursor::Custom(event_loop.create_custom_cursor(source)));
                    }
                    Err(e) => eprintln!("window: cursor: {e}"),
                },
            }
        }
        // SetMousePos's warp (the screens' through the overlay, the input layer's through exo_backend's devices): the
        // system cursor moved to the window's (x, height - 1 - y). Only a real window that has the focus moves it (a
        // window in the background leaves the user's cursor alone).
        let exo_warp = self.exo.as_mut().and_then(|e| e.devices.warp_request.take());
        if let (Some((x, y)), Some(a)) = (self.warp_pending.take().or(exo_warp), &self.active) {
            let height = a.window.inner_size().height as i32;
            if a.window.has_focus() {
                let (tx, ty) = crate::overlay::warp_position((x, y), height);
                let to = winit::dpi::PhysicalPosition::new(tx, ty);
                match a.window.set_cursor_position(to) {
                    Ok(()) => println!("window: the cursor moved to ({}, {}) (SetMousePos)", to.x, to.y),
                    Err(e) => eprintln!("window: the cursor was not moved to ({x}, {}): {e}", height - 1 - y),
                }
            } else {
                println!("window: the cursor warp to ({x}, {}) left: the window has no focus", height - 1 - y);
            }
        }
        if let Some(window) = self.active.as_ref().map(|a| &a.window).or(self.window.as_ref()) {
            window.request_redraw();
        }
    }
}

/// Hysteresis rising-edge detector for analog controller triggers `(LT, RT)` in `0.0..=1.0`.
/// Returns `(next_down, pressed_edges)`.
pub(crate) fn step_triggers(prev: (bool, bool), triggers: (f32, f32)) -> ((bool, bool), (bool, bool)) {
    let edge = |was: bool, v: f32| {
        let now = if was { v > 0.3 } else { v > 0.5 };
        (now, now && !was)
    };
    let (l_now, l_press) = edge(prev.0, triggers.0);
    let (r_now, r_press) = edge(prev.1, triggers.1);
    ((l_now, r_now), (l_press, r_press))
}

/// What --play's camera is made like once no conversation camera holds the view: the last camera drawn (its near
/// and far planes) at the module camera's own field of view. The conversation's cameras (a placed camera's, the
/// animated one's, the dialogue camera's angles) have their own and the module camera (CClientExoApp::
/// GetModuleCamera, whose fov ProcessInput's pick and GetReticlePoint project with: play_ui.rs `style_fov`) keeps
/// the camera style's; drawing the play with the last conversation camera's (40 after the prologue's opening)
/// put what the player sees out of step with what the mouse picks and where the reticles go (the user's 15c).
fn play_like(current: &Camera, play_fov: f32) -> Camera {
    Camera { fov: play_fov, ..current.clone() }
}

#[cfg(test)]
mod play_camera_tests {
    use super::*;

    /// After the prologue's opening conversation (its last camera: placed camera 31, fov 40) the play camera is
    /// at the module's field of view again, its planes kept.
    #[test]
    fn the_play_camera_takes_back_the_module_field_of_view() {
        let mut last = Camera::new(glam::Vec3::new(53.67, 76.13, 2.8), 88.9, -3.4);
        last.fov = 40.0;
        last.near = 0.25;
        let like = play_like(&last, 55.0);
        assert_eq!((like.fov, like.near, like.far), (55.0, 0.25, last.far));
    }

    #[test]
    fn controller_triggers_fire_rising_edge_with_hysteresis() {
        let (down, edges) = step_triggers((false, false), (0.2, 0.49));
        assert_eq!((down, edges), ((false, false), (false, false)));
        // Pulling RT past 0.5 triggers a single rising edge.
        let (down, edges) = step_triggers(down, (0.0, 0.75));
        assert_eq!((down, edges), ((false, true), (false, true)));
        // Staying above 0.3 stays latched without refiring.
        let (down, edges) = step_triggers(down, (0.0, 0.35));
        assert_eq!((down, edges), ((false, true), (false, false)));
        // Releasing below 0.3 resets latch; pulling LT fires left rising edge.
        let (down, edges) = step_triggers(down, (0.8, 0.1));
        assert_eq!((down, edges), ((true, false), (true, false)));
        // Pulling RT again after release refires RT cleanly while LT stays held.
        let (down, edges) = step_triggers(down, (0.6, 0.9));
        assert_eq!((down, edges), ((true, true), (false, true)));
    }
}
