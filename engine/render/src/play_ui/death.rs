use tsl_gui::world::Mem;
use winit::keyboard::KeyCode;

use super::PlayUi;
use crate::gui;
use crate::death_sequence::DeathSequence;
use crate::gui_death::{self, Choice, Death, Effect};

/// The death display up and the client's death sequence.
pub(super) struct DeathUp {
    pub display: Death,
    pub sequence: DeathSequence,
    /// The display is in the manager's panels.
    pub added: bool,
}

impl PlayUi {
    /// Before the simulation's frame: TempDeathUpdate runs while the viewer plays the client, and it reads the client's
    /// GetGameOver (the sequence on), GetAreaNotReadyToDisplay (a loading screen up) and the GUI manager's (the
    /// modal panels: a box over the game holds the check).
    pub(super) fn death_before_frame(&mut self) {
        let modal = self.world.r32(self.world.manager + 0x98).unwrap_or(0) as i32;
        let t = &mut self.sim.runner.server.temp_death;
        t.enabled = true;
        t.game_over = self.death.as_ref().is_some_and(|d| d.sequence.active);
        t.area_not_ready = self.loading.is_some();
        t.modal = modal;
    }

    /// After the simulation's frame: a game over TempDeathUpdate called starts the client's; the display's
    /// and the sequence's per-frame updates run; a TempDeathUpdate that gave up says so once.
    pub(super) fn death_after_frame(&mut self, dt: f32, scene: &tsl_render::scene::Scene, play: Option<&mut tsl_render::window::Play>) {
        let last = self.sim.runner.server.temp_death.last;
        if last.is_some_and(|l| l.is_err()) && !self.death_left_said {
            self.death_left_said = true;
            println!("ui: TempDeathUpdate: a call of the check or of the get-up was left (the area walk, a reputation, a safe location within 5 m or the resurrection effect: the simulation could not work one out): the fallen do not get up this time");
        }
        for line in std::mem::take(&mut self.sim.runner.server.temp_death.notes) {
            println!("ui: {line}");
        }
        let mut play = play;
        let now = self.clock.ms() as u32;
        if self.sim.runner.server.temp_death.take_game_over() && self.death.as_ref().is_none_or(|d| !d.sequence.active) {
            self.game_over(scene, play.as_deref_mut());
        } else if self.death.is_none()
            && let Some(p) = play.as_deref_mut()
        {
            // No game over (a load took it away): the death camera the last one started goes (camera_view.rs).
            let _ = tsl_render::camera_view::leader_death(p, scene, false, None, self.sim.runner.server.area.as_ref());
        }
        // The death camera stays on the creature it was built on: its place and facing each frame.
        if self.death.is_some()
            && let Some(p) = play
            && p.modes.death_subject.is_some()
        {
            p.modes.death_subject = self.death_camera_target();
        }
        if let Some(d) = self.death.as_mut() {
            if let Err(e) = d.display.frame(&mut self.world, dt) {
                eprintln!("ui: game over display: {e}");
            }
            // UpdateDeathSequence reads GetHighResolutionTimer / 1000 (the wall clock) and keeps it in every
            // frame. Here the UI clock (frame_clock.rs: the frames' milliseconds headless, the wall clock in a window): never
            // the session's, which a save restarts (the reading went backwards and the wrapping difference added 4.29e6 s).
            d.sequence.update(now);
        }
        self.death_last_ms = now;
    }

    /// After `sim.frame`: when a party member falls while at least one companion is still standing,
    /// honour the "Party Killed" auto-pause option (reason 9: "Party Member Down", 0xa59d) and switch
    /// control to the next living party member if the controlled leader went down.
    pub(super) fn party_down_after_sim(
        &mut self,
        scene: &mut tsl_render::scene::Scene,
        mut play: Option<&mut tsl_render::window::Play>,
        paused: bool,
    ) {
        let pauses = std::mem::take(&mut self.sim.runner.server.temp_death.death_auto_pauses);
        let switches = std::mem::take(&mut self.sim.runner.server.temp_death.player_death_switches);
        let party = crate::menu_data::party(&self.sim.runner);
        let is_alive = |id: u32| {
            self.sim.runner.creature_of(id).is_some_and(|c| {
                c.data.object.current_hit_points() > 0 && c.data.effect_fields.ai_state != 0
            })
        };
        let any_living = party.iter().copied().any(is_alive);
        // If everyone is down or game over is already pending/active, let TempDeathUpdate's game over take over.
        if !any_living
            || self.sim.runner.server.temp_death.game_overs > 0
            || self.death.is_some()
        {
            return;
        }
        let in_dialogue = self.talk.is_some() || self.sim.runner.server.dialogue.gui_state != 0;
        let leader = self.sim.runner.server.party.controlled_creature();
        let leader_down = !switches.is_empty() || (leader != 0 && party.contains(&leader) && !is_alive(leader));
        if leader_down && !in_dialogue {
            for line in self.input.party_switch(&mut self.sim, None) {
                println!("{line}");
            }
            for line in self.sim.follow_control(scene, play.as_deref_mut()) {
                println!("{line}");
            }
            // Clear stale target lock or follow drive if switching off a downed leader.
            if let Some(p) = play.as_deref_mut() {
                p.route = None;
            }
        }
        if !pauses.is_empty() && self.input.autopause.party_killed && !in_dialogue {
            if let Some(ap) = self.input.auto_pause(
                tsl_render::input::autopause::PARTY_KILLED,
                "Party Member Down",
                paused || self.pause_request,
            ) {
                self.pause_reason = ap;
                self.pause_panel_kind = None;
                self.pause_request = true;
            }
        }
    }

    /// The scene instance, place and facing of the creature the death camera is built on when it is not the player's: the last party member the
    /// death effect killed (`TempDeath::last_killed`). None for the player's own (it was the last, or none was noted), or a creature with no scene
    /// instance (the camera is on the player then, and a line says so).
    fn death_camera_target(&self) -> Option<(usize, glam::Vec3, f32)> {
        let id = self.sim.runner.server.temp_death.last_killed.filter(|&id| id != self.sim.pc)?;
        let Some(instance) = self.sim.instance_of(id) else {
            println!("ui: game over: the last party member killed ({id:#x}) has no scene instance: the death camera is on the player");
            return None;
        };
        let c = self.sim.runner.creature_of(id)?;
        let (p, o) = (c.data.object.position(), c.data.object.orientation());
        Some((instance, glam::Vec3::from(p), if o[0] == 0.0 && o[1] == 0.0 { 0.0 } else { o[1].atan2(o[0]) }))
    }

    fn game_over(&mut self, scene: &tsl_render::scene::Scene, play: Option<&mut tsl_render::window::Play>) {
        let mut sequence = self.death.take().map(|d| d.sequence).unwrap_or_default();
        // is the last frame's reading (UpdateDeathSequence stores it every frame, running or not): the first update
        // of the sequence adds one frame, not the clock's whole reading.
        sequence.last_ms = self.death_last_ms;
        sequence.set(true);
        let _ = self.show_hud(false);
        let display = match Death::new(&mut self.world) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("ui: game over: the death display: {e}");
                return;
            }
        };
        let m = self.world.manager;
        let added = self.world.tcall(gui::F_ADD_PANEL, m, &[display.p.panel, 1, 1]).is_ok();
        self.world.reset_scratch();
        let mut up = DeathUp { display, sequence, added };
        if let Err(e) = up.display.added(&mut self.world) {
            eprintln!("ui: game over: OnPanelAdded: {e}");
        }
        let texts: Vec<String> = [("LBL_MESSAGE", tsl_gui::snapshot::Class::Label), ("BTN_LASTSAVE", tsl_gui::snapshot::Class::Button), ("BTN_LOADGAME", tsl_gui::snapshot::Class::Button), ("BTN_QUIT", tsl_gui::snapshot::Class::Button)]
            .iter()
            .filter_map(|(t, class)| up.display.p.get(t).map(|c| crate::gui_menu::text_of(&mut self.world, *class, c)))
            .collect();
        // The camera is built on the creature the client's names, the last party member the death effect killed (SetLastPartyMemberTempKilled
        // from OnApplyDeath ); the player's when that is the player or none was (the field starts as the client made it).
        let target = self.death_camera_target();
        let camera = match play.and_then(|p| tsl_render::camera_view::leader_death(p, scene, true, target, self.sim.runner.server.area.as_ref())) {
            Some(line) => line,
            None => "no death camera (no player, or one already)".to_string(),
        };
        let f = gui_death::DEATH_FADE;
        let tsl_sim::server::Server { cutscene, clock, .. } = &mut self.sim.runner.server;
        cutscene.start_global_fade(clock, i32::from(f.fade_in), f.wait, f.length, [0.0; 3]);
        println!(
            "ui: game over: the panels hidden, the death display up ({}), {camera}, the fade to black after {} s over {} s",
            texts.join(" | "),
            f.wait,
            f.length
        );
        self.death = Some(up);
    }

    /// The display's draws, after the fades (its layer 1 above the fade's 0).
    pub(super) fn death_draws(&mut self) -> Vec<tsl_gui::mem::Draw> {
        let Some(d) = self.death.as_ref().filter(|d| d.added) else { return Vec::new() };
        let panel = d.display.p.panel;
        let w = &mut self.world;
        if w.tcall(gui::F_PANEL_DRAW, panel, &[self.gui_dt.to_bits()]).is_err() {
            return Vec::new();
        }
        w.reset_scratch();
        w.take_draws()
    }

    /// Whether the display has the input (SetInputClass(2, 0): the GUI's alone).
    pub(super) fn death_captures(&self) -> bool {
        self.death.as_ref().is_some_and(|d| d.added)
    }

    /// A key while the display is up: virtual method's events (Enter 0x27, Escape as back 0x28; the menu's events for the
    /// rest), one line for a key that does nothing.
    pub(super) fn death_key(&mut self, key: KeyCode) {
        let event = match key {
            KeyCode::Escape => Some(gui_death::EV_QUIT),
            _ => crate::gui_menu::menu_event(key),
        };
        match event.and_then(|e| gui_death::choice_of(e, true, true)) {
            Some(choice) => self.death_choose(choice),
            None => println!("ui: game over: key {key:?} does nothing (virtual method answers 0x27 and 0x2d, 0x28, 0x29)"),
        }
    }

    /// The left button while the display is up: through the manager (its press and release), a release on one of the
    /// three buttons runs its handler.
    pub(super) fn death_click(&mut self, down: bool) {
        let (c, line) = match gui::mouse::manager_button(&mut self.world, down, false) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("ui: game over mouse: {e}");
                return;
            }
        };
        if down {
            return;
        }
        let Some(d) = self.death.as_ref() else { return };
        let tag = c.and_then(|c| d.display.p.tag(c)).unwrap_or("").to_string();
        let choice = match tag.as_str() {
            "BTN_LASTSAVE" => Some(Choice::LastSave),
            "BTN_LOADGAME" => Some(Choice::LoadGame),
            "BTN_QUIT" => Some(Choice::Quit),
            _ => None,
        };
        match choice {
            Some(choice) => self.death_choose(choice),
            None => println!("ui: game over: a click on no button ({line})"),
        }
    }

    fn death_choose(&mut self, choice: Choice) {
        let slots = crate::saveslots::list(&self.menu.saves, false);
        let pc_name = self
            .sim
            .runner
            .server
            .party
            .table
            .as_ref()
            .map(|t| t.pc_name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("{} {}", self.player.first_name, self.player.last_name).trim().to_string());
        let last_save = slots.first().is_some_and(|s| pc_name.is_empty() || s.pc_name.is_empty() || s.pc_name.eq_ignore_ascii_case(&pc_name));
        let Some(d) = self.death.as_mut() else { return };
        let effects = d.display.choose(choice, slots.len(), last_save);
        if effects.is_empty() {
            println!("ui: game over: {choice:?} refused: the display's half second is not over (delay={:.3})", d.display.delay);
            return;
        }
        println!("ui: game over: {choice:?}: {effects:?}");
        for e in effects {
            match e {
                Effect::SequenceOff => {
                    if let Some(d) = self.death.as_mut() {
                        d.sequence.set(false);
                    }
                }
                Effect::Request(1, 0, 1) => {
                    println!("ui: game over: shut down to the main menu requested : the game's main loop destroys the server, shows the main menu and shuts the in-game GUI down in its one process; here the game's window closes, its process ends with the main menu's exit code (newgame.rs MAIN_MENU_EXIT) and the menu process that started it shows the main menu again (a game started on its own ends)");
                    self.pending = Some(tsl_render::overlay::Request::MainMenu);
                }
                Effect::Request(a, b, c) => println!("ui: game over: the client's request (its main loop's; not modelled here)"),
                Effect::ResetScreens => println!("ui: game over: (the client options' screens reset) is not modelled"),
                Effect::SaveListBuilt | Effect::SaveListDeleted => {}
                Effect::DeathRemoved(_remove) => {
                    // Always take gameover_p off the GUI manager when dropping `self.death` so a
                    // failed or deferred load can never leave an orphaned modal panel (R2-39b).
                    if let Some(d) = self.death.take()
                        && d.added
                    {
                        let m = self.world.manager;
                        let _ = self.world.tcall(crate::gui_menu::F_REMOVE_PANEL, m, &[d.display.p.panel]);
                        self.world.reset_scratch();
                    }
                }
                Effect::SaveListAdded => {
                    // The save list over the game, as the options' Load Game opens it in `--play`.
                    let stop = |e: tsl_gui::world::Stop| e.to_string();
                    let r = self
                        .menu
                        .open(&mut self.world, &mut self.sim.runner, &self.player, Some(crate::gui_menu::ScreenId::Options))
                        .map_err(stop)
                        .and_then(|_| self.menu.open_saveload(&mut self.world, &mut self.sim.runner, &self.player, false).map_err(stop));
                    if let Err(e) = r {
                        println!("ui: game over: the load screen did not open: {e}");
                    }
                    self.print_menu();
                }
                Effect::MessageBox(strref) => {
                    let text = self.world.host.talk(strref);
                    println!("ui: game over: message {strref:#x}: {}", String::from_utf8_lossy(&text));
                    self.show_message_strref(strref);
                }
                Effect::LastSaveLoaded => match slots.first() {
                    Some(slot) => {
                        println!("ui: game over: load the last save {}", slot.folder);
                        self.pending = Some(tsl_render::overlay::Request::Load(slot.dir.clone()));
                    }
                    None => println!("ui: game over: no last save to load"),
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tsl_render::overlay::Overlay;
    use tsl_sim::area::Thing;
    use tsl_world::ObjectId;

    /// The hit points of a creature of the area (current, bonus) set.
    fn set_hp(r: &mut tsl_sim::script::Runner, id: u32, hp: i16) {
        match r.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
            Some(Thing::Creature(c)) => {
                c.data.object.current_hp = hp as i32 as u32;
                c.data.object.bonus_hp = 0;
            }
            _ => panic!("no creature {id:#x}"),
        }
    }

    /// UpdateDeathSequence reads a clock no save restarts: the UI's (frame_clock.rs), the frames' headless. A game over after
    /// 90 frames and a save begins from the last frame's reading, so after 30 more frames the sequence has
    /// run 1 s; the session clock a save restarted gave about 0 (and a wrapping difference of 4.29e6 s when it ran backwards).
    #[test]
    fn the_death_sequence_runs_on_the_frames_clock_and_no_save_restarts_it() {
        let Some(mut s) = super::super::conversation_window_tests::session("deathclock") else { return };
        for _ in 0..90 {
            s.ui.frame(1.0 / 30.0, &mut s.scene, Some(&mut s.play), false);
        }
        s.ui.saved(&Ok(String::new()));
        assert_eq!(s.ui.death_last_ms, 3000, "the last frame's reading (90 frames of 33.33 ms)");
        s.ui.game_over(&s.scene, Some(&mut s.play));
        let up = s.ui.death.as_ref().expect("the display is up");
        assert!(up.sequence.active && up.sequence.last_ms == 3000, "the sequence counts from the last frame");
        for _ in 0..30 {
            s.ui.frame(1.0 / 30.0, &mut s.scene, Some(&mut s.play), false);
        }
        let sequence = s.ui.death.as_ref().expect("still up").sequence;
        assert!((sequence.elapsed - 1.0).abs() < 0.01, "30 frames of 1/30 s: {}", sequence.elapsed);
        assert_eq!(sequence.last_ms, 4000);
    }

    /// TempDeathUpdate over the 201TEL party: nothing while no viewer plays the client; one member down is
    /// no game over; every member of the client's party down calls once, and
    /// with the client's GetGameOver set (the death sequence on) the update stops at its first test.
    #[test]
    fn every_party_member_down_is_a_game_over() {
        let Some(game) = tsl_render::steam_install() else { return };
        let save = std::path::Path::new("__REDEMPTION_TEST_SAVES__/201TEL");
        if !save.is_dir() {
            return;
        }
        let mut r = crate::menu_data::runner_for_save(&game, save).expect("the save's simulation");
        let party: Vec<u32> = r.server.party.client_slots.clone();
        assert!(party.len() > 1, "a party of more than one: {party:?}");
        set_hp(&mut r, party[0], 0);
        assert!(tsl_sim::party_world::temp_death_update(&mut r, 16_000).is_none(), "no client, no update");
        r.server.temp_death.enabled = true;
        let out = tsl_sim::party_world::temp_death_update(&mut r, 16_000).expect("ran");
        let out = out.unwrap_or_else(|_| panic!("the first run gives up only at the hostile check, after a second"));
        assert!(out.ran && out.any_down && !out.all_down && !out.game_over, "{out:?}");
        assert!(!r.server.temp_death.take_game_over());
        for &id in &party {
            set_hp(&mut r, id, -3);
        }
        let out = tsl_sim::party_world::temp_death_update(&mut r, 16_000).expect("ran");
        assert!(out.is_ok_and(|o| o.all_down && o.game_over), "{out:?}");
        assert!(r.server.temp_death.take_game_over());
        assert!(!r.server.temp_death.take_game_over(), "taken once");
        // The client's game over on: GetGameOver answers 1 and nothing more is checked.
        r.server.temp_death.game_over = true;
        let out = tsl_sim::party_world::temp_death_update(&mut r, 16_000).expect("ran");
        assert!(out.is_ok_and(|o| !o.ran), "{out:?}");
        assert!(!r.server.temp_death.take_game_over());
    }
}
