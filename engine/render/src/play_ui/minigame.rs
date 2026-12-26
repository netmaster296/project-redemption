//! The turret minigame in `redemption --play --scripts`.
//!
//! This file is that flow over the viewer: the session (minigame_host.rs, tsl-minigame over the scene) is made when the module's area
//! has the struct, it goes when the simulation's input class (its `cutscene.input_class`, what SetInputClass writes) is 1, the
//! camera, the mouse and the HUD follow it, and a script's SetInputClass(0) or a module change ends it. Every input that does
//! nothing says why. Only the turret (the struct's Type 2) is hosted: the swoop race (Type 1) is deferred for later work.

use glam::Vec3;
use tsl_render::minigame_host::{Area, MOUSE_DIVISOR as MOUSE_FULL, Session};
use tsl_render::minigame_input::{self, Input};
use tsl_render::scene::Scene;
use tsl_render::window::Play;
use winit::keyboard::KeyCode;

use super::PlayUi;
use crate::playsim::PlaySim;

/// A made minigame (the session) and what feeds it.
pub struct Run {
    pub session: Session,
    /// The minigame's own copy of the standalone input layer; None when it could not be made (said once at the start).
    input: Option<Input>,
    /// SetInputClass(1) has run: the camera is the minigame's, the input is its class, the game goes.
    going: bool,
    /// Game seconds run, and when the status line was last printed.
    seconds: f32,
    status_at: f32,
    /// Shots the player made at the last status line (the line says the rate).
    shots_said: u32,
    /// The damage events posted, for the log.
    hits: u32,
    ignored_keys: std::collections::BTreeSet<String>,
    /// Creatures with no scene instance a bolt passed (said once each), and whether the input dropped for a conversation was said.
    no_instance: std::collections::BTreeSet<u32>,
    said_talk_input: bool,
    /// The instances of the player's creature the turret view hides (MainLoop's detach), to be shown again when the class goes back
    /// to 0 (SetInputClass case 0's AttachPlayerGameObjectToArea).
    detached: Vec<usize>,
    /// Party member ids detached from the scene by `CSWCCreature::AttachToScene` (hides
    /// all `in_party!= 0` creatures while `GetMiniGame!= 0`, keeping followers like T3-M4 and
    /// party Atton from standing outside the Ebon Hawk in the hangar).
    detached_party: std::collections::HashSet<u32>,
    /// Set when the run's module loaded with the input class already 1 (MainLoop load block: it detaches the player's
    /// model there and nowhere else). Cleared once the hiding has happened, so a runtime 0 to 1 change (SetInputClass case 1
    /// which detaches nothing) hides nothing later in the run.
    hide_at_load: bool,
}

/// The turn at which the drive's scanning hand turns back (the tunnel's z limits are -135 and 70 degrees).
const SCAN_LEFT: f32 = -128.0;
const SCAN_RIGHT: f32 = 63.0;
/// A bolt's speed in the turret (the gun bank's Speed 0.2 and the player's 100).
const BOLT_SPEED: f32 = 100.2;

/// The area's answers, over the simulation and the
/// walkmesh.
struct Hits<'a> {
    sim: &'a PlaySim,
    rooms: Option<&'a tsl_walkmesh::Area>,
    damage: Vec<(u32, i32)>,
    /// The creatures whose models were not there to meet (said once each), and the lines to print.
    no_instance: Option<&'a mut std::collections::BTreeSet<u32>>,
    lines: Vec<String>,
}

impl Area for Hits<'_> {
    fn world_hit(&mut self, _scene: &Scene, from: [f32; 3], to: [f32; 3]) -> bool {
        let Some(rooms) = self.rooms else { return false };
        (0..rooms.rooms.len()).any(|room| rooms.room_mesh(room).is_some_and(|mesh| matches!(mesh.any_hit(from, to), Ok(Some(_)))))
    }

    fn object_hit(&mut self, scene: &Scene, from: [f32; 3], to: [f32; 3]) -> Option<u32> {
        let sim = self.sim;
        let area = sim.runner.server.area.as_ref()?;
        let (a, b) = (Vec3::from(from), Vec3::from(to));
        // GetFirstObjectInArea / GetNextObjectInArea: the area's list in its order; the first creature or placeable whose
        // model the segment meets. A creature whose server object has set (a party member:
        // the runner's `party_member`, which feeds the client creature's flag_11ac the same way) is passed over. the engine tests
        // at the head of each step that the bullet still has its 0xaaab behaviour: the first hit deletes the bullet, so the
        // first hit is the only one, as here.
        for &id in &area.list {
            let id = id.0;
            let kind = area.get(tsl_world::ObjectId(id));
            if !matches!(kind, Some(tsl_sim::Thing::Creature(_) | tsl_sim::Thing::Placeable(_))) {
                continue;
            }
            if let Some(tsl_sim::Thing::Creature(c)) = kind
                && (sim.runner.party_member(id) || (c.data.object.current_hp as i32) <= 0)
            {
                continue;
            }
            let Some(body) = sim.instance_of_object(id) else {
                // The client has not drawn it (`--client match`: a creature a script made after the load has no scene instance):
                // a bolt passes through, and the log says so once.
                if let Some(seen) = self.no_instance.as_mut()
                    && seen.insert(id)
                {
                    let tag = area.get(tsl_world::ObjectId(id)).map(|t| String::from_utf8_lossy(&t.object().tag).into_owned()).unwrap_or_default();
                    let why = if crate::playsim::messages() {
                        "the render client draws a creature a few frames after the server makes it: a bolt that passes it before that cannot meet its model"
                    } else {
                        "`--client match` draws no creature a script made after the load: a bolt cannot meet its model, so it cannot be shot"
                    };
                    self.lines.push(format!("minigame: {tag} ({id:#x}) has no scene instance when a bolt passes ({why})"));
                }
                continue;
            };
            // The model and what hangs on it.
            let parts = std::iter::once(body).chain((0..scene.instances.len()).filter(|&i| scene.instances[i].attach.is_some_and(|(p, _)| p == body)));
            for i in parts {
                if scene.instances.get(i).is_some_and(|inst| !inst.hidden) && scene.instance_ray(i, a, b).is_some() {
                    return Some(id);
                }
            }
        }
        None
    }

    fn post_damage(&mut self, object: u32, damage: i32) {
        self.damage.push((object, damage));
    }
}

impl PlayUi {
    /// Whether a minigame is on (it has gone: SetInputClass(1) ran): the HUD, the cursor and the walking give way to it.
    pub(super) fn minigame_on(&self) -> bool {
        self.minigame.as_ref().is_some_and(|run| run.going)
    }

    /// The cursor's place in the window (WM_MOUSEMOVE): the minigame's input layer keeps the window's own, as the game's does.
    pub(super) fn minigame_cursor(&mut self, x: f32, y: f32, window: (u32, u32)) {
        if let Some(input) = self.minigame.as_mut().and_then(|run| run.input.as_mut()) {
            input.set_window(window);
            input.cursor(x as i32, y as i32);
        }
    }

    /// Routes the live gamepad stick (`x` right, `y` up) to the turret minigame's `Axes::pad`.
    pub(super) fn set_minigame_pad_stick(&mut self, stick: (f32, f32)) {
        if let Some(input) = self.minigame.as_mut().and_then(|run| run.input.as_mut()) {
            input.set_pad_stick(stick);
        }
    }

    /// The headless drive's OS (`warpmsg=always|moved`): whether a SetCursorPos to where the cursor already is posts a WM_MOUSEMOVE.
    pub(super) fn minigame_drive_warp_message(&mut self, always: bool) {
        match self.minigame.as_mut().and_then(|run| run.input.as_mut()) {
            Some(input) => {
                input.set_warp_always_posts(always);
                println!(
                    "ui: warpmsg={}: the headless OS {} a WM_MOUSEMOVE for the minigame's SetMousePos warp when the cursor is already at its point ({})",
                    if always { "always" } else { "moved" },
                    if always { "posts" } else { "does not post" },
                    if always { "a hand off the mouse reads (0, -1) at every poll: the turret creeps down" } else { "assumes the Windows rule that the message goes with a cursor that moved: a hand off the mouse reads nothing; whether the real game drifts a resting hand is the owner's hand check" }
                );
            }
            None => println!("ui: warpmsg: no minigame input layer is up"),
        }
    }

    /// The headless drive's hand on the mouse: the cursor moved by this many pixels (right, down) from where the layer holds it.
    pub(super) fn minigame_drive_aim(&mut self, dx: f32, dy: f32) {
        if let Some(input) = self.minigame.as_mut().filter(|r| r.going).and_then(|run| run.input.as_mut()) {
            input.cursor_by(dx as i32, dy as i32);
        }
    }

    /// The headless drive's closed-loop hand (`aim=seek[;GAIN[;OX;OY]]`): a hand that looks at the screen and moves the mouse toward the
    /// hostile creature nearest the turret that it can see, as a player aims at what is running at the ship. It is not a reading of the
    /// window's pixels: it picks its target from the simulation (reputation for hostility, hit points, party membership, the creatures'
    /// positions and a velocity computed from them across frames) and then aims only at what the view can hold: a creature counts when
    /// it is hostile, alive, not a party member, has a visible scene instance (the render client draws a creature a few frames after the
    /// server makes it) and its reticle point (what a click on it picks
    /// pick.rs `reticle_world`) lies on the screen in front of the camera. The error from the screen's middle (where the turret looks:
    /// the camera is the turret's hook, so the gun's line is the view's middle) is turned into the mouse's travel by the game's own
    /// rule, which is the one a hand uses: the cursor to the right turns the turret right, and the cursor DOWN pitches it UP (ProcessInput's
    /// `-poll(0x18) / 20`: the "Reverse Minigame YAxis" option off), at most one full deflection (20 px) a frame.
    /// `OX;OY` shift the aimed point on the screen (a hand's lead, or where the bolts really land beside the view's middle). Returns the
    /// line to print when the target changed.
    pub(super) fn minigame_drive_seek(&mut self, scene: &Scene, gain: f32, offset: (f32, f32)) -> Option<String> {
        let size = self.size;
        let pc = self.sim.pc;
        let reversed = self.options.game_bit(crate::client_options::game::REVERSE_MINIGAME_Y);
        self.minigame.as_ref().filter(|r| r.going)?;
        let camera = self.mg_camera.clone()?;
        let area = self.sim.runner.server.area.as_ref()?;
        let mut best: Option<(f32, u32, Vec3, String)> = None;
        self.seek_frame = self.seek_frame.wrapping_add(1);
        for &id in &area.list {
            let id = id.0;
            let Some(c) = area.creature(tsl_world::ObjectId(id)) else { continue };
            if id == pc || self.sim.runner.party_member(id) || c.data.object.current_hit_points() as i32 <= 0 {
                continue;
            }
            // A hand shoots what comes at the ship: the creatures that stand still (the hangar's four extra troopers) are not followed;
            // a creature counts for a second after it last moved.
            let position = Vec3::from(c.data.object.position());
            let seen = self.seek_seen.entry(id).or_insert((position, self.seek_frame, Vec3::ZERO));
            // Its speed over the last frame (a hand sees how fast a creature runs and aims ahead of it).
            seen.2 = (position - seen.0) * 30.0;
            if seen.2.length() > 0.6 {
                seen.1 = self.seek_frame;
            }
            seen.0 = position;
            if self.seek_frame.wrapping_sub(seen.1) > 30 {
                continue;
            }
            let velocity = seen.2;
            let hostile = self.sim.runner.reputation(id, pc).is_some_and(|r| r <= 10) || self.sim.runner.reputation(pc, id).is_some_and(|r| r <= 10);
            if !hostile {
                continue;
            }
            let Some(instance) = self.sim.instance_of_object(id) else { continue };
            if scene.instances.get(instance).is_none_or(|i| i.hidden) {
                continue;
            }
            let Some(at) = tsl_render::pick::reticle_world(scene, instance) else { continue };
            // The bolt flies 100.2 m a second (the bank's 0.2 and the player's 100: minigame_host.rs a_shot_flies...), so the aimed point
            // is where the creature will be when the bolt gets there.
            let at = at + velocity * (camera.position.distance(at) / BOLT_SPEED);
            let (p, side) = tsl_render::pick::project(&camera, size, at);
            if side == 2 || p.x < 0.0 || p.y < 0.0 || p.x >= size.0 as f32 || p.y >= size.1 as f32 {
                continue;
            }
            let distance = camera.position.distance(at);
            if best.as_ref().is_none_or(|b| distance < b.0) {
                best = Some((distance, id, p, String::from_utf8_lossy(&c.data.object.tag).into_owned()));
            }
        }
        let Some((_, id, p, tag)) = best else {
            // Nothing in sight: a hand looks about for what comes, sweeping the turret across its range (the tunnel's turn limits,
            // z -135 to 70 degrees: the sweep turns back near each) at a steady 14 px a frame, and holds the pitch where it is.
            let turn = self.minigame.as_ref().and_then(|r| r.session.offset()).map_or(0.0, |o| o[2]);
            if turn <= SCAN_LEFT {
                self.seek_scan = 1.0;
            } else if turn >= SCAN_RIGHT {
                self.seek_scan = -1.0;
            }
            let dx = (self.seek_scan * 14.0) as i32;
            if let Some(input) = self.minigame.as_mut().and_then(|run| run.input.as_mut()) {
                input.cursor_by(dx, 0);
            }
            if self.seek_target.take().is_some() {
                return Some(format!("ui: minigame: the hand sees no hostile creature on the screen: it sweeps the turret {} (turn {turn:.0})", if self.seek_scan > 0.0 { "right" } else { "left" }));
            }
            return None;
        };
        let (ex, ey) = (p.x + offset.0 - size.0 as f32 / 2.0, p.y + offset.1 - size.1 as f32 / 2.0);
        let hand = |e: f32| (e * gain).clamp(-MOUSE_FULL, MOUSE_FULL).round() as i32;
        let (dx, dy) = (hand(ex), hand(if reversed { ey } else { -ey }));
        let line = (self.seek_target != Some(id)).then(|| format!("ui: minigame: the hand follows {tag} ({id:#x}) at {:.0},{:.0} on the screen: {ex:+.0},{ey:+.0} from the middle", p.x, p.y));
        self.seek_target = Some(id);
        if let Some(input) = self.minigame.as_mut().and_then(|run| run.input.as_mut()) {
            input.cursor_by(dx, dy);
        }
        line
    }

    /// A mouse button (0 left, 1 right) while the minigame is on: an event of its class (0x19 and 0x1a, fires the turret for
    /// a press). True when the minigame took it.
    pub(super) fn minigame_button(&mut self, which: u8, down: bool) -> bool {
        let talking = self.talk.is_some();
        let Some(run) = self.minigame.as_mut().filter(|r| r.going) else { return false };
        if talking {
            // ProcessInput leaves the minigame's controls alone while 107PER's conversation forces the events.
            if down {
                println!("ui: minigame: the {} button does nothing while a conversation is up (ProcessInput's minigame step is skipped then)", if which == 0 { "left" } else { "right" });
            }
            return true;
        }
        if let Some(input) = run.input.as_mut() {
            input.button(which, down);
        }
        true
    }

    /// A key while the minigame is on: an event of its class where keymap.2da has one (Space is MGshoot, Escape PauseMinigame, W A S D
    /// and the arrows the keys' axes), else nothing, and the log says so once per key.
    pub(super) fn minigame_key(&mut self, key: KeyCode, pressed: bool) {
        let Some(run) = self.minigame.as_mut() else { return };
        let Some(input) = run.input.as_mut() else { return };
        match input.key_event(key) {
            Some(_) => input.key(key, pressed),
            None => {
                if pressed && run.ignored_keys.insert(format!("{key:?}")) {
                    println!("ui: minigame: key {key:?} does nothing here: keymap.2da has no row of the minigame's input class (icminigame 1) on it (Space fires, W A S D and the arrows steer, Escape is PauseMinigame)");
                }
            }
        }
    }

    /// The module changed: a minigame of the module left behind is over (its Gobs are in the old scene).
    pub(super) fn minigame_left(&mut self) {
        self.minigame_paused = false;
        if let Some(run) = self.minigame.take() {
            println!("ui: minigame: ended by the module change after {} frames ({} shots, {} presses with the gun cooling, {} hits)", run.session.frames, run.session.shots, run.session.cooling, run.hits);
        }
        self.minigame_checked.clear();
    }

    /// The warp the minigame's input layer asked of the window (CExoInput::SetMousePos: the cursor back at the middle), once.
    pub(super) fn minigame_warp(&mut self) -> Option<(f32, f32)> {
        let run = self.minigame.as_mut().filter(|r| r.going)?;
        run.input.as_mut()?.take_warp().map(|(x, y)| (x as f32, y as f32))
    }

    /// One frame of the minigame, after the simulation's (CSWCArea::Update's order is the scene's update and then the
    /// minigame's; ProcessInput's aim and the events' fire come first).
    pub(super) fn minigame_frame(&mut self, scene: &mut Scene, play: Option<&mut Play>, dt: f32) {
        // Not made yet: the module's area holds a MiniGame struct (CSWCArea::LoadArea's CSWMiniGame::Load).
        if self.minigame.is_none() && self.minigame_checked != self.module {
            self.minigame_checked = self.module.clone();
            self.minigame_start(scene, play.as_deref());
        }
        let class = self.sim.runner.server.cutscene.input_class;
        let rooms = rooms_of(play.as_deref(), self.sim.runner.server.area.as_ref());
        let talking = self.talk.is_some();
        let reversed = self.options.game_bit(crate::client_options::game::REVERSE_MINIGAME_Y);
        let Some(run) = self.minigame.as_mut() else { return };
        let mut hits = Hits { sim: &self.sim, rooms, damage: Vec::new(), no_instance: Some(&mut run.no_instance), lines: Vec::new() };
        if class == 1 && !run.going {
            // SetInputClass(1): the module's camera, then Go.
            run.going = true;
            run.session.go(scene, &mut hits);
            println!("ui: minigame: the input class is 1: SetCamera and Go (the HUD, the cursor and the walking give way to the turret)");
        } else if class != 1 && run.going {
            // SetInputClass(0): a script hands the game back (a_106per_cut's second branch). Case 0 puts the player's creature back
            run.going = false;
            self.mg_camera = None;
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::MinigameMusic(None));
            if !run.detached.is_empty() {
                let n = run.detached.len();
                scene.show_instances(&std::mem::take(&mut run.detached));
                println!("ui: minigame: the player's creature is attached to the scene again ({n} instances shown: SetInputClass(0), CClientExoAppInternal::AttachPlayerGameObjectToArea )");
            }
            for member_id in std::mem::take(&mut run.detached_party) {
                if let Some(body) = self.sim.instance_of(member_id) {
                    let mut to_show = vec![body];
                    for (idx, inst) in scene.instances.iter().enumerate() {
                        if inst.attach.is_some_and(|(parent, _)| parent == body) {
                            to_show.push(idx);
                        }
                    }
                    scene.show_instances(&to_show);
                }
            }
            println!("ui: minigame: handed back: the input class is {class} after {} frames ({} shots, {} presses with the gun cooling, {} hits); the game itself stays loaded", run.session.frames, run.session.shots, run.session.cooling, run.hits);
        }
        let mut pause = None;
        // CSWCCreature::AttachToScene: any creature with in_party!= 0 is
        // detached from the scene ONLY while the minigame is actively running (`run.going`),
        // keeping party followers (T3-M4, party Atton) from standing outside the Ebon Hawk
        // while ensuring SetInputClass(0) restores PC/party visibility cleanly afterwards.
        if run.going {
            for &member_id in &self.sim.runner.server.party.creatures {
                if member_id == self.sim.pc && run.hide_at_load {
                    continue;
                }
                if let Some(body) = self.sim.instance_of(member_id)
                    && scene.instances.get(body).is_some_and(|inst| !inst.hidden)
                {
                    let hidden = scene.hide_instances(body);
                    if !hidden.is_empty() && run.detached_party.insert(member_id) {
                        println!(
                            "ui: minigame: party member {member_id:#x} detached from the scene ({} instances hidden: CSWCCreature::AttachToScene hides in-party creatures while GetMiniGame!= 0)",
                            hidden.len()
                        );
                    }
                }
            }
        }
        if run.going {
            if run.hide_at_load {
                let body = self.sim.instance_of(self.sim.pc);
                let n = detach_once(&mut run.hide_at_load, &mut run.detached, || body.map(|b| scene.hide_instances(b)).unwrap_or_default());
                if n > 0 {
                    println!("ui: minigame: the player's creature is detached from the scene ({n} instances hidden, once: MainLoop calls the creature's dispatch table with 0 and SetPlayerCreature(OBJECT_INVALID) in its load block when the module loads with the input class 1; SetInputClass detaches nothing at runtime)");
                }
            }
            if !talking {
                run.said_talk_input = false;
                // GetEvents for class 1 and what ProcessInput and read of it.
                let frame = run.input.as_mut().map(|i| i.frame()).unwrap_or_default();
                for _ in 0..frame.fires {
                    run.session.fire(scene, &mut hits);
                }
                pause = frame.pause;
                run.session.aim(scene, &mut hits, &frame.axes, reversed, dt);
            } else if let Some(input) = run.input.as_mut() {
                // The conversation's class: ProcessInput's minigame step is skipped, the events are the conversation's.
                input.drain(minigame_input::TALK_CLASS);
                if !run.said_talk_input {
                    run.said_talk_input = true;
                    println!("ui: minigame: a conversation is up: the mouse, the keys and the buttons move and fire nothing (ProcessInput's minigame step is skipped while the input class is 3)");
                }
            }
        }
        run.session.frame(scene, &mut hits, dt);
        run.seconds += dt;
        let camera = if run.going { run.session.camera(scene, &mut hits) } else { None };
        let damage = std::mem::take(&mut hits.damage);
        for line in run.session.take_log().into_iter().chain(std::mem::take(&mut hits.lines)) {
            println!("ui: {line}");
        }
        if run.going && run.seconds - run.status_at >= 5.0 {
            run.status_at = run.seconds;
            let shots = run.session.shots - run.shots_said;
            run.shots_said = run.session.shots;
            println!("ui: minigame: {:.0} s: {shots} shots in the last 5 s ({} presses with the gun cooling), {} hits; {}", run.seconds, run.session.cooling, run.hits, run.session.status());
        }
        self.mg_camera = camera;
        // The script event 0xb with the bullet's damage (AddEventDeltaTime(0, 0, object, object, 10, event)): the
        // object's user-defined script runs with the damage as the event number (107PER's k_sith_damage applies it).
        for (object, points) in damage {
            run.hits += 1;
            let tag = self.sim.runner.server.area.as_ref().and_then(|a| a.get(tsl_world::ObjectId(object))).map(|t| String::from_utf8_lossy(&t.object().tag).into_owned()).unwrap_or_default();
            let aim = run.session.offset().map(|a| format!("{:.1}, {:.1}", a[0], a[2])).unwrap_or_default();
            println!("ui: minigame: a bullet hit {tag} ({object:#x}) with the aim at pitch, turn {aim}: the user-defined event {points} posted to it (CScriptEvent 0xb, AddEventDeltaTime 10)");
            self.sim.runner.signal_bullet_damage(object, points);
        }
        if let Some(event) = pause {
            self.minigame_pause(event);
        }
    }

    /// cases 0xe0 (the Pause key) and 0xfd (PauseMinigame, Escape): CSWCModule::RestoreCamera and SetInputClass(0, 1)
    /// only when the camera mode is 5, the free-look camera; the minigame's
    /// SetInputClass(1) sets no camera mode (CSWCModule::LoadModule's 3 stays), so in the turret the case only toggles the pause
    /// (SetPausedByCombat(!paused, 4, 0)): the game stands still with the turret's camera, its fire cases do nothing (they test
    /// GetPausedByCombat), and the same key ends it. The viewer holds this pause itself (`holds_pause`).
    pub(super) fn minigame_pause(&mut self, event: u32) {
        self.minigame_paused = !self.minigame_paused;
        println!(
            "ui: minigame: {}: the camera mode is not the free look (5), so the camera and the input class stay the turret's and only the pause is toggled (SetPausedByCombat): {}",
            if event == 0xfd { "PauseMinigame (Escape)" } else { "Pause" },
            if self.minigame_paused { "paused, the same key ends it" } else { "the game goes on" }
        );
    }

    /// A frame of the viewer begins: the minigame's input layer is told the frame's length when the run is headless (the clock rule,
    /// frame_clock.rs; minigame_input.rs `Input::tick`).
    pub(super) fn minigame_tick(&mut self, headless_dt: Option<f32>) {
        if let Some(input) = self.minigame.as_mut().and_then(|r| r.input.as_mut()) {
            input.tick(headless_dt);
        }
    }

    /// A frame while the minigame's pause holds the game: GetEvents for its class still runs and answers the pause cases
    /// (nothing fires, nothing is steered, the cursor is not put back).
    pub(super) fn minigame_paused_frame(&mut self) {
        let event = self.minigame.as_mut().filter(|r| r.going).and_then(|run| run.input.as_mut()).and_then(|input| input.paused_frame());
        if let Some(event) = event {
            self.minigame_pause(event);
        }
    }

    /// The minigame of the module's area: its ARE's "MiniGame" struct and the layout's tracks.
    fn minigame_start(&mut self, scene: &mut Scene, play: Option<&Play>) {
        // Replace retail KOTOR II space-turret rail sections (`421dxn` & `505ond`) with our full
        // 6-DOF Ace Combat 8 Ebon Hawk space dogfighting engine ONLY when the Redeemed expansion
        // pack is mounted (`pack_mounted == true`), preserving 100% vanilla turret parity in Classic mode!
        if self.sim.pack_mounted
            && let Some(seg) = tsl_sim::phase_d::SpaceTurretSegment::from_module(&self.module)
        {
            println!(
                "ui: space_combat: replacing vanilla rail-shooter turret in {} with full 6-DOF Ace Combat 8 Ebon Hawk dogfight ({:?})",
                self.module, seg
            );
            self.sim.runner.server.cutscene.set_input_class(0);
            tsl_sim::phase_d::launch_space_turret_segment(&mut self.sim.runner, seg);
            return;
        }
        let server = &self.sim.runner.server;
        let area_name = server.module.entry_area.clone();
        let read = |ext: &str| tsl_formats::ResType::from_extension(ext).and_then(|t| server.resman.read(&area_name, t).ok().flatten());
        let Some(are) = read("are") else { return };
        let Some(gff) = tsl_formats::gff::Gff::parse(&are).ok() else { return };
        let Some(tsl_formats::gff::Value::Struct(mini)) = gff.root.get("MiniGame") else { return };
        let kind = mini.get("Type").and_then(tsl_formats::gff::Value::as_int).unwrap_or(0);
        if kind != 2 {
            // The swoop race is deferred for later work: this viewer hosts the turret only. MainLoop's SetInputClass(1, 1)
            // (Server::load_area) would leave the module with a class no screen here answers, so the class is put back at 0.
            println!("ui: minigame: {} has a MiniGame struct of Type {kind} (the swoop race): not hosted (the viewer plays the turret, Type 2); the input class is put back to 0 so the module can be walked", self.module);
            self.sim.runner.server.cutscene.set_input_class(0);
            return;
        }
        let layout = read("lyt");
        let rooms = rooms_of(play, self.sim.runner.server.area.as_ref());
        let mut hits = Hits { sim: &self.sim, rooms, damage: Vec::new(), no_instance: None, lines: Vec::new() };
        match Session::start(scene, &mut hits, &are, layout.as_deref(), &self.module) {
            Ok(mut session) => {
                for line in session.take_log() {
                    println!("ui: {line}");
                }
                let input = match Input::new(&self.game, self.size) {
                    Ok(input) => Some(input),
                    Err(e) => {
                        println!("ui: minigame: the input layer could not be made ({e}): the turret can be neither steered nor fired");
                        None
                    }
                };
                println!(
                    "ui: minigame: loaded in {} (CSWMiniGame::Load of the area's MiniGame struct: the turret, {} tracks, the player on {:?}); it goes when the input class is 1",
                    self.module,
                    session.world.game.tracks.len(),
                    session.world.game.player.and_then(|p| session.world.objects.follower(p)).map(|f| f.track),
                );
                self.minigame = Some(Run { session, input, going: false, seconds: 0.0, status_at: 0.0, shots_said: 0, hits: 0, ignored_keys: Default::default(), no_instance: Default::default(), said_talk_input: false, detached: Vec::new(), detached_party: Default::default(), hide_at_load: self.sim.runner.server.cutscene.input_class == 1 });
            }
            Err(e) => println!("ui: minigame: not made in {}: {e}", self.module),
        }
    }
}

/// The area's walkmesh, for the minigame's walls: the walking world's (the server's area when --play walks on it,
/// `World::Server`).
fn rooms_of<'a>(play: Option<&'a Play>, server: Option<&'a tsl_render::area::SimArea>) -> Option<&'a tsl_walkmesh::Area> {
    play?.world.ground(server).sim().map(|area| &area.walkmesh)
}

/// MainLoop's detach rule (inside its load block only - SetInputClass case 1 attaches and hides
/// the mouse but detaches nothing, and case 0 puts back only what the load detached): a module that loaded with the
/// input class 1 hides the player's creature once, and never again in the run. `hide_at_load` is set when the run is
/// made; it clears at the first frame whose `hide` answers instances - so when the render client builds the creature's
/// instance a few frames after the load, the hiding waits for it - and a later 0 to 1 class change hides nothing.
/// The instances given back are what a hand-back (class 0) shows again. The number hidden.
fn detach_once(hide_at_load: &mut bool, detached: &mut Vec<usize>, hide: impl FnOnce() -> Vec<usize>) -> usize {
    if !*hide_at_load {
        return 0;
    }
    let hidden = hide();
    if hidden.is_empty() {
        return 0;
    }
    *hide_at_load = false;
    detached.extend(hidden.iter().copied());
    hidden.len()
}

#[cfg(test)]
mod detach_tests {
    use super::detach_once;

    /// A module that loads with the input class 1 (107PER): the hide waits for the render client's instance (it is
    /// built a few frames after the load), happens once, and never happens again - the same instances shown back
    /// by anything else in the run stay shown.
    #[test]
    fn a_module_loaded_with_the_class_hides_the_player_once() {
        let (mut pending, mut detached) = (true, Vec::new());
        assert_eq!(detach_once(&mut pending, &mut detached, Vec::new), 0);
        assert_eq!(detach_once(&mut pending, &mut detached, || vec![4, 5, 6]), 3);
        assert_eq!(detached, vec![4, 5, 6]);
        assert_eq!(detach_once(&mut pending, &mut detached, || vec![4, 5, 6]), 0);
        assert!(!pending);
    }

    /// SetInputClass(1) at runtime: the creature was not detached at the load and
    /// nothing hides now.
    #[test]
    fn a_runtime_class_change_detaches_nothing() {
        let (mut pending, mut detached) = (false, Vec::new());
        assert_eq!(detach_once(&mut pending, &mut detached, || vec![1, 2]), 0);
        assert!(detached.is_empty());
    }

    /// The hand-back (case 0's AttachPlayerGameObjectToArea) has exactly what the load hid, and a second class 1
    /// later in the same run hides nothing.
    #[test]
    fn the_hand_back_shows_only_what_was_hidden() {
        let (mut pending, mut detached) = (true, Vec::new());
        assert_eq!(detach_once(&mut pending, &mut detached, || vec![7, 8]), 2);
        let shown = std::mem::take(&mut detached);
        assert_eq!(shown, vec![7, 8]);
        assert_eq!(detach_once(&mut pending, &mut detached, || vec![7, 8]), 0);
        assert!(detached.is_empty());
    }
}
