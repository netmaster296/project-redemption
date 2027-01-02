//! A GUI drawn over `--play`'s scene (redemption HUD and conversation window, src/play_ui.rs
//! in the binary): the window hands it the input first and draws it after the scene; the
//! headless drive and the screenshot do the same. The viewer knows nothing of what it draws.

use winit::keyboard::KeyCode;

use crate::camera::Camera;
use crate::scene::Scene;
use crate::window::Play;

/// The input events (the movie thread's Bink loop) ends the movie showing on, even
/// an unskippable one: a pressed event of keymap.2da's row 0x10 (Options, default key O), 0x11
/// (MGshoot, Space), 0x4d (ArrowUp) or 0x4e (ArrowDown); it also clears the input queue
/// (CExoInput::ClearEvents), so the key does nothing else.
pub const CANCEL_EVENTS: [u32; 4] = [0x10, 0x11, 0x4d, 0x4e];

/// The keymap.2da event a key is under the game's default bindings (the `character` column of
/// rows action216 'O', action217 'Space', action285a 'UP' and action285b 'Down'), if one of
/// `CANCEL_EVENTS`.
pub fn cancel_event_of(key: KeyCode) -> Option<u32> {
    Some(match key {
        KeyCode::KeyO => 0x10,
        KeyCode::Space => 0x11,
        KeyCode::ArrowUp => 0x4d,
        KeyCode::ArrowDown => 0x4e,
        _ => return None,
    })
}

/// What the overlay's frame asks of the viewer.
#[derive(Clone, Debug, Default)]
pub struct Framed {
    /// The keys and the mouse are the overlay's this frame (a conversation is up): the
    /// player isn't driven and mouse look is off.
    pub captured: bool,
    /// The camera to draw with (a conversation's), in place of the follow camera.
    pub camera: Option<Camera>,
    /// The game asks for its pause (CClientExoAppInternal::SetAutoPaused: an enemy sighted, a
    /// new target in combat mode, per swkotor2.ini's [Autopause Options]): the viewer pauses.
    pub pause: bool,
    /// The brightness exponent the options screen's gamma slider chose, when it
    /// changed since the last frame: the viewer draws with it.
    pub gamma: Option<f32>,
    /// The frame-buffer glow the options' Frame Buffer switch chose, when it changed.
    pub glow: Option<bool>,
    pub soft_shadows: Option<bool>,
}

/// A saved game the overlay's save screen asks to be written: the slot's
/// folder and number, the name typed, and what the game puts in savenfo.res from its own state.
#[derive(Clone, Debug, Default)]
pub struct SaveRequest {
    /// "000002 - Game1": the folder in the saves folder.
    pub folder: String,
    pub number: u32,
    /// SAVEGAMENAME.
    pub name: String,
    /// AREANAME: the area's name.
    pub area_name: String,
    /// PORTRAIT0..2: the party's portraits, the leader first.
    pub portraits: Vec<String>,
    /// TIMEPLAYED (GetTotalPlayedSeconds).
    pub played: u32,
    /// CHEATUSED.
    pub cheat: u8,
}

/// A mouse cursor image: its pixels (RGBA, top row first) and its hot spot (cursor.rs reads the game's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CursorImage {
    pub width: u32,
    pub height: u32,
    pub hot_x: u32,
    pub hot_y: u32,
    pub rgba: Vec<u8>,
}

/// What the window shows as the mouse cursor: hidden while the game
/// draws its own (the software mode), the system's, or the game's own image with its hot spot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowCursor {
    Hidden,
    /// Hidden and held in the window (a minigame: the cursor is put back at the middle each frame, and a sweep that outran a
    /// frame must not carry it onto another window).
    Grabbed,
    Default,
    Image(CursorImage),
}

/// Where a SetMousePos warp puts the system cursor in the window: (x, height - 1 - y) of its (x, y counted from the
/// window's bottom), which undoes the container's `height - y - 1`.
pub fn warp_position(warp: (i32, i32), height: i32) -> (i32, i32) {
    (warp.0, height - 1 - warp.1)
}

/// What a renderer restart (ReInitAurora) sets on the swap chain: v-sync (the options' V-Sync)
/// and frame-rate limit (`0` = Unlimited, else `30 | 60 | 120 | 144`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RendererRestart {
    pub vsync: bool,
    pub fps_limit: u32,
}

/// The display the Resolution screen chose: the window follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayChange {
    pub width: u32,
    pub height: u32,
    pub refresh: u32,
}

/// What the overlay asks of the viewer besides drawing: a saved game loaded in place of the
/// scene, or the game written into a slot (with a screenshot of the scene taken first).
#[derive(Clone, Debug)]
pub enum Request {
    /// The slot folder to load.
    Load(std::path::PathBuf),
    Save(SaveRequest),
    /// The game over's Main Menu (then the client's main loop at : CAppManager::DestroyServer, DisplayMainMenu(0)
    /// CGuiInGame::ShutDown, the menu music): the game's window closes and its process ends with newgame.rs `MAIN_MENU_EXIT`, which the menu
    /// process that started it (gui.rs `main`: the game is a process of its own the menu waits for) answers with the main menu again. A game
    /// started on its own (`redemption --save.. --play`) ends.
    MainMenu,
}

/// A full-window takeover (a movie a script played): the viewer draws it in place of the scene
/// and runs no frames, as the game's script thread sits in WaitForMovie, until it is over.
pub trait Takeover {
    /// Brings it up to now; false when it is over.
    fn step(&mut self) -> bool;
    /// Esc or the left button's release.
    fn cancel(&mut self, why: &'static str);
    /// A pressed input event (keymap.2da's row): the movie thread's ends the movie
    /// showing on a few of them, skippable or not.
    fn input_event(&mut self, event: u32) {
        let _ = event;
    }
    /// The window closing: everything ends.
    fn cancel_all(&mut self, why: &'static str);
    /// The window's focus changed.
    fn focus(&mut self, gained: bool);
    fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::TextureView, format: wgpu::TextureFormat, size: (u32, u32));
    /// Over: the seconds it took.
    fn finish(self: Box<Self>) -> f64;
}

/// The loading screen over a module change, a save or a load (CClientExoAppInternal::ShowLoadScreen
/// and HideLoadScreen, SetLoadBarProgress: the overlay owns the screen, the viewer presents it
/// between the stages of a load that blocks).
#[derive(Clone, Copy, Debug)]
pub enum Loading<'a> {
    /// ShowLoadScreen for the module `module` (its picture), `saving` for the save's label.
    Show { module: &'a str, saving: bool },
    /// SetLoadBarProgress(value, 1).
    Bar(i32),
    /// Loading finished: bar at 100%, held until the player presses A / Space / Enter / Click.
    Ready,
    /// HideLoadScreen(1, ..) and what MainLoop does after it (the fade in).
    Hide,
    /// Only what MainLoop does after it: the new overlay of a loaded game starts the fade in
    /// (the old one, which showed the screen, is gone with the game it belonged to).
    Resume,
}

/// The save writer's first and last bar values ( SetLoadBarProgress(0, 0) and
/// (100, 0)).
pub const SAVE_BAR_START: i32 = 0;
pub const SAVE_BAR_END: i32 = 100;

pub trait Overlay {
    fn time_scale(&self) -> f32 {
        1.0
    }
    /// A pass of the window's loop, before anything else of it (window.rs `step`: also while a movie plays or a module
    /// move waits, when `frame` is not called): what runs on the wall clock and not on the frames' capped and scaled
    /// time reads it here. CExoInput's blocked events do.
    /// A headless run never calls it.
    fn wall_clock(&mut self) {}
    /// A stage of the loading screen. The overlay draws it (`draw`) while `loading_up`.
    fn loading(&mut self, stage: Loading) {
        let _ = stage;
    }
    /// The loading screen is up: the viewer draws the overlay alone, over black.
    fn loading_up(&self) -> bool {
        false
    }
    /// The loading screen has finished loading and is waiting for player confirmation to continue.
    fn loading_waiting(&self) -> bool {
        false
    }
    /// Whether the user setting to pause on loading screens until confirmed is enabled.
    fn wait_on_load_screen(&self) -> bool {
        false
    }
    /// Initial frame-rate limit (`0` = Unlimited, else `30 | 60 | 120 | 144`) from `[Redemption Options] FpsLimit`.
    fn fps_limit(&self) -> u32 {
        0
    }
    /// Dismisses a waiting loading screen (Gamepad A, Space, Enter, or Left Mouse release).
    fn loading_confirm(&mut self) {}
    /// Switches the active party leader forward (`true`, next living) or backward (`false`, previous living).
    fn switch_party(&mut self, _forward: bool) -> bool {
        false
    }
    /// A takeover to run now, if the simulation asked for one (polled each frame).
    fn takeover(&mut self) -> Option<Box<dyn Takeover>> {
        None
    }
    /// A video effect a script turned on or off since the last frame (EnableVideoEffect, DisableVideoEffect), for the
    /// scene's frames from now on; taken before each frame is drawn.
    fn video_effect(&mut self) -> Option<crate::effects::ScriptEffect> {
        None
    }
    /// Notifies the overlay when first-person free-look camera (`CapsLock` / `R3`) enters or exits
    /// so it applies the leader's `appearance.2da` `freelookeffect` (e.g., T3-M4's blue droid camera
    /// filter in `videoeffects.2da` row 1) and hides the player's own mesh while looking through it.
    fn set_freelook_active(&mut self, _active: bool) {}
    /// The takeover ended after `seconds`.
    fn takeover_done(&mut self, seconds: f64) {
        let _ = seconds;
    }
    /// Movies the simulation asked for that no takeover has played yet: a module move waits for
    /// them (a script's PlayMovie holds its script until the movie is over, so the game shows it
    /// before the StartNewModule after it; StartNewModule's own load movies are asked in the same frame as
    /// the move, so the window shows them first too: the game plays them over the load, redemption before it).
    fn movies_pending(&self) -> bool {
        false
    }
    /// A pause the overlay holds by itself (the minigame's: PauseMinigame, the Pause key in it), on top of the game's
    /// one pause below.
    fn holds_pause(&self) -> bool {
        false
    }
    /// True while a conversation or cutscene dialog window is active (so Space-pause / combat
    /// auto-pause cannot freeze dialogue progression).
    fn in_conversation(&self) -> bool {
        false
    }
    /// The game's pause before each frame, for the overlay's boxes (GetPausedByCombat, client_pause.rs): the window's
    /// own pause (`game`: Space, the automatic pauses, the boxes' toggles) and its focus pause (`other`, no game pause).
    fn pause_state(&mut self, _game: bool, _other: bool) {}
    /// The game's pause toggled by the overlay since the last call (a box's or a script's SetPausedByCombat carried out
    /// at the client frame: TogglePauseRequest, the same state Space toggles): the window flips its pause.
    fn take_pause_toggle(&mut self) -> bool {
        false
    }
    /// The drive's input for this frame (x, y) as ProcessInput leaves it (`input::drive_hold`:
    /// zeroed while the keys are held less than 0.3 s against the player's pending actions, which
    /// are cleared after it); unchanged by default.
    fn drive_input(&mut self, input: (f32, f32), dt: f32) -> (f32, f32) {
        let _ = dt;
        input
    }
    /// Once a frame, before the player's frame; the overlay's own simulation steps `dt`
    /// (not when `paused`).
    fn frame(&mut self, dt: f32, scene: &mut Scene, play: Option<&mut Play>, paused: bool) -> Framed;
    /// A key pressed (not a repeat) or released. True when the overlay took it.
    fn key(&mut self, key: KeyCode, pressed: bool, scene: &Scene, play: Option<&mut Play>) -> bool;
    /// The mouse at window pixel x, y of a window `window` big.
    fn mouse_move(&mut self, x: f32, y: f32, window: (u32, u32));
    /// The left button pressed (`down`) or released, with the camera the scene is drawn
    /// with. True when the overlay took it.
    fn mouse_button(&mut self, down: bool, scene: &Scene, camera: &Camera, play: Option<&mut Play>) -> bool;
    /// Mouse look (the right button, Ctrl, or the "Mouse Look" option without them) went on or off.
    fn mouse_look(&mut self, _on: bool) {}
    /// The "Mouse Look" option (CClientOptions +8 bit 1) inverts the right button's and Ctrl's
    /// mouse look now: on, and not in input class 2 or 3 (a GUI screen, a conversation).
    fn mouse_look_inverted(&self) -> bool {
        false
    }
    fn wheel(&mut self, up: bool);
    /// The right mouse button pressed or released (the left one is `mouse_button`); a minigame's event 0x1a.
    fn right_button(&mut self, _down: bool) {}
    /// Where the window should put the cursor (client x, y in pixels), once: CExoInput::SetMousePos, which ProcessInput calls each frame
    /// of a minigame.
    fn cursor_warp(&mut self) -> Option<(f32, f32)> {
        None
    }
    /// Updates the area camera vertical FOV (degrees) after a module transition or camera-style change.
    fn set_fov(&mut self, _fov: f32) {}
    /// Updates the live 3D framebuffer dimensions after a window resize so HUD projections match the 3D aspect ratio.
    fn resized(&mut self, _size: (u32, u32)) {}
    /// Refreshes HUD reticle/minimap projections against the post-step rendered camera and scene poses (no 1-frame lag).
    fn sync_hud(&mut self, _scene: &Scene, _camera: &Camera, _play: Option<&Play>) {}
    /// A transition went: the scene and the --play state are `module`'s now.
    fn travelled(&mut self, module: &str, scene: &Scene, play: &Play);
    /// `travelled`, with the tag of the waypoint the transition named (LinkedTo, lowercased;
    /// empty when there is none), so the simulation places the party where the game does.
    fn travelled_at(&mut self, module: &str, tag: &[u8], scene: &Scene, play: &Play) {
        let _ = tag;
        self.travelled(module, scene, play);
    }
    /// Runs post-transition arrival setup (`playsim::load_hold`) while the loading screen is still
    /// up, so creatures/doors/placeables are populated before GPU upload and transition autosave.
    fn finish_load(&mut self, _scene: &mut Scene, _play: Option<&mut Play>) {}
    /// Characters typed (a key's text), after its `key`.
    fn text(&mut self, _text: &str) {}
    /// The module move the overlay's simulation decided since the last call (its own transition
    /// handlers': tsl-sim's `Runner::transitions`), if any. An overlay that answers this sets
    /// `Play::server_travel`, so --play's own subarea model stays out of it.
    fn transition(&mut self) -> Option<tsl_sim::transition::Destination> {
        None
    }
    /// The server's current area when --play walks on it (`World::Server`, `--client messages`: the game's client walks
    /// the player on the server's area, SetPrecalculatedPosition ); None otherwise.
    fn walking_area(&self) -> Option<&crate::area::SimArea> {
        None
    }
    /// E with --play on the server's area: the door ahead within reach (as `Play::use_door` finds it) opened or closed
    /// by the client's open-door message to the server; the line to print. None: no door, or no server here.
    fn use_door_ahead(&mut self, _play: &crate::window::Play) -> Option<String> {
        None
    }
    /// Nearest interactable object ahead of the controlled party member (computers, terminals,
    /// workbenches, containers, doors, talkable NPCs, transition triggers) for diegetic HUD prompts
    /// when the vanilla HUD is hidden: `(verb, display_name)`, e.g. `("USE", "Computer Console")`.
    fn nearest_interact_prompt(&self, _play: &crate::window::Play) -> Option<(String, String)> {
        None
    }
    /// Directly cycles the in-scene target reticle forward (`next == true`) or backward (`next == false`)
    /// through `PlayUi::select_step`, bypassing `KeyCode::KeyE` / `hide_vanilla_hud` interaction routing
    /// so controller `RB`/`LB` target cycling always works cleanly in Redeemed Mode.
    fn cycle_target_step(&mut self, _next: bool, _play: &mut Play) -> bool {
        false
    }
    /// What the overlay asked since the last call (the save screen's pick), if anything.
    fn request(&mut self) -> Option<Request> {
        None
    }
    /// The mouse cursor the window should show, when it changed since the last call.
    fn window_cursor(&mut self) -> Option<WindowCursor> {
        None
    }
    /// A warp of the system cursor (CExoInput::SetMousePos: the window's x and y counted from its bottom, height - y -
    /// 1 of a GUI y), once: the container window's to its OK button.
    fn screen_cursor_warp(&mut self) -> Option<(i32, i32)> {
        None
    }
    /// ReInitAurora ran (the Advanced Graphics screen closed with a change, the Graphics screen with the force
    /// speed box touched): the options the swap chain can follow now, once. The anti-aliasing, the texture pack
    /// and the anisotropy need a new renderer, which the viewer has at its next start.
    fn renderer_restart(&mut self) -> Option<RendererRestart> {
        None
    }
    /// The display the Resolution screen changed, once.
    fn display_change(&mut self) -> Option<DisplayChange> {
        None
    }
    /// Kills a live simulation creature (e.g., a Kinrath slain via Redeemed real-time combat)
    /// through authentic KOTOR II `EffectDeath` + `OnApplyDeath` + lootable body-bag spawning.
    fn kill_sim_creature(&mut self, _id: u32, _scene: &mut Scene) {}
    /// Triggers a low-HP surrender cutscene for a live simulation superboss (e.g., Peragus Hangar
    /// Prototype Mining Droid `pr_106_boss` -> `pr_106_surr` Light / Dark / Undivided dialogue).
    fn trigger_sim_boss_surrender(&mut self, _id: u32, _scene: &mut Scene) {}
    /// Wakes the Exile safely back on the Telos Polar Plateau (`261tel`) with stashed weapons
    /// restored if knocked out inside the "White Silence" Polar Vision (`PR_DISTURB_261TEL == 2`).
    fn abort_polar_vision_ko(&mut self, _scene: &mut Scene, _play: Option<&mut Play>) -> bool {
        false
    }
    /// Non-lethal KO abort for any Galactic Unarmed Fighting Circuit cage bout: clamps Exile to
    /// 1 HP, stands down hostile challengers, restores stowed weapons, and unlocks/opens the ring
    /// door instead of triggering Game Over.
    fn abort_unarmed_ring_ko(&mut self, _scene: &mut Scene, _play: Option<&mut Play>) -> bool {
        false
    }
    /// Declares party companion sim IDs currently driven by an external combat controller
    /// (with their live world `(sim_id, position, facing_rad)`) so `PlaySim::mirror_creatures`
    /// yields ownership without rubber-banding while keeping `tsl-sim` coordinates in sync.
    fn set_external_companions(&mut self, _overrides: &[(u32, glam::Vec3, f32)]) {}
    /// Updates live camera world position and player parry/evade state for Telos Surface /
    /// Military Base spatial VFX, crossfire deflection, and Tank Droid boss telegraph checks.
    fn set_telos_runtime_view(
        &mut self,
        _camera_pos: glam::Vec3,
        _flags: crate::window::RedeemedPlayerCombatFlags,
    ) {
    }
    /// Forwards a real-time Redeemed combat hit on a module creature to live Telos subsystems
    /// (`SwoopDrivebyState::on_creature_damaged` and `TelosTankBossState::on_damaged`).
    fn on_redeemed_sim_hit(&mut self, _hit: crate::window::RedeemedSimHitEvent, _scene: &mut Scene) {}
    /// Forwards a Force Push / Whirlwind / Force Wave cast to `SwoopDrivebyState::on_force_push`.
    fn on_redeemed_force_push(&mut self, _push: crate::window::RedeemedForcePushEvent, _scene: &mut Scene) {}
    /// Forwards a Force Stun / Stasis / Insanity / Knockdown on a module creature to `SwoopDrivebyState`.
    fn on_redeemed_creature_stun(&mut self, _stun: crate::window::RedeemedCreatureStunEvent, _scene: &mut Scene) {}
    /// Syncs `ForceWheelState` `PR_FW_LOADOUT` (`KIND_STRING`) into/out of `GLOBALVARS.res`.
    fn sync_force_wheel_globals(&mut self, _load: bool, _pt: &mut dyn crate::window::PlaytestHook) {}
    /// Snapshot of live Telos Surface / speeder / swoop finisher HUD & prompt context.
    fn telos_live_hud_context(&self) -> crate::window::TelosLiveHudContext {
        crate::window::TelosLiveHudContext::default()
    }
    /// Executes an instant `[Y] FINISHER!` on a prone swoop mercenary when in strict prone window.
    fn on_telos_finisher_request(&mut self, _scene: &mut Scene) -> Option<crate::swoop_driveby::SwoopFinisherExecution> {
        None
    }
    /// Handles Interact press near Camp #1 broken speeder, enemy swoop wreck, or operational utility speeder.
    fn on_telos_speeder_interact(&mut self, _scene: &mut Scene) -> bool {
        false
    }
    /// Drains mounted utility speeder Force/Grenade pass-through actions (never forcing dismount).
    fn take_telos_speeder_combat_actions(&mut self) -> Vec<crate::player_speeder::SpeederCombatAction> {
        Vec::new()
    }
    /// Applies active `232tel` Awakened Tank Golem Force-Sight POV camera & `FrameEffects` when running.
    fn apply_telos_golem_vision(&mut self, _fx: &mut crate::effects::FrameEffects, _camera: &mut Camera) {}
    /// F5: the quicksave's request (slot 0, "QUICKSAVE"), if the overlay can make one.
    fn quicksave(&mut self) -> Option<SaveRequest> {
        None
    }
    /// Graceful live hot-reload save request into dedicated isolated slot `000099 - PR_HOTRELOAD`.
    /// Returns `Err(reason)` during unsavable moments (dialogue/cutscene, minigame, loading, game over).
    fn hot_reload_save_request(&mut self) -> Result<SaveRequest, &'static str> {
        Err("hot-reload save unsupported by overlay")
    }
    /// Automatic transition autosave (`000001 - AUTOSAVE`, slot 1) when entering `module`,
    /// gated by `modulesave.2da` (`AutoSaveOnEnter`) and `Options -> Gameplay -> AutoSave`.
    fn autosave_request(&mut self, _module: &str) -> Option<SaveRequest> {
        None
    }
    /// Script-triggered autosave (`DoSinglePlayerAutoSave`), polled once per frame by the viewer.
    fn take_script_autosave(&mut self) -> Option<SaveRequest> {
        None
    }
    /// Called after an autosave completes (updates played-time clock & feedback log without
    /// changing `sim.save_dir` or leaving `last_save_folder` dangling).
    fn autosaved(&mut self, _result: &Result<String, String>) {}
    /// The overlay's server simulation, which a save writes the game from (tsl-sim's `save.rs`).
    fn server(&self) -> Option<&tsl_sim::server::Server> {
        None
    }
    /// Flushes client-side state (such as live minimap fog-of-war bits) into `server` right before saving.
    fn sync_before_save(&mut self) {}
    /// Zero-allocation per-frame simulation/HUD telemetry snapshot from the latest `Overlay::frame`.
    fn frame_telemetry(&self) -> crate::perf_telemetry::OverlayFrameTelemetry {
        crate::perf_telemetry::OverlayFrameTelemetry::default()
    }
    /// The window lost OS focus: clear any held/hovered GUI state so clicks or drags do not get stuck.
    fn focus_lost(&mut self) {}
    /// The mouse cursor left the window: clear stale hover state so clicks outside do not trigger HUD buttons.
    fn cursor_left(&mut self) {}
    /// The active input class for gamepad button mapping (`Class::Gui`/`Dialog`/`MiniGame`/`Play`).
    fn input_class(&self) -> crate::gamepad::Class {
        crate::gamepad::Class::Play
    }
    /// Live gamepad stick aiming (`(-1..=1, -1..=1)`) routed to an active turret minigame (`Class::MiniGame`).
    fn minigame_pad_stick(&mut self, _stick: (f32, f32)) {}
    /// Gamepad HUD slot navigation/activation in `Class::Play` (`0x2f` Left, `0x30` Right,
    /// `0x31` Up, `0x32` Down, `0x27` Accept/A, `0x28` Back/B). Returns `true` when consumed by
    /// HUD slot focus (otherwise `A`/`B` fall through to default action / cancel combat).
    fn pad_hud_event(&mut self, _event: u32) -> bool {
        false
    }
    /// Handles a raw gamepad frame `(prev, cur, dt)` directly for modal UIs that consume native
    /// analog sticks, triggers, and dedicated buttons (Ship-Selector Terminal, Custom Combo Builder).
    /// Returns `true` when consumed (skipping `Class::Gui` keyboard synthesis).
    fn pad_frame(&mut self, _prev: &crate::gamepad::PadFrame, _cur: &crate::gamepad::PadFrame, _dt: f32) -> bool {
        false
    }
    /// Whether world-projected floating combat damage numbers are currently enabled in Options
    /// (propagated cleanly to both Classic `tsl-sim` and Redeemed `PlaytestHook`).
    fn floating_damage_numbers_enabled(&self) -> bool {
        true
    }
    /// The game was written (or the write failed): the line to show.
    fn saved(&mut self, _result: &Result<String, String>) {}
    /// Suppresses vanilla in-game HUD chrome (`mipc28x6` corner panels, minimap, action queue,
    /// target menu, feedback log) while keeping all vanilla modal screens (Equip/Inventory/Party/
    /// Map/Journal/Options/Save/Load menus, Dialog, Trade, Pazaak, Area Transitions, Barks,
    /// Tutorials, Loading, Fades, Death screen, and Cursor) intact.
    fn set_hide_vanilla_hud(&mut self, _hide: bool) {}
    /// Hides ONLY the vanilla bottom-left 6-slot action bar (replaced by Redeemed's 8-slot bar)
    /// while keeping the entire rest of the vanilla KOTOR II HUD (minimap, top-right menus,
    /// bottom-right portraits/vitals, target reticle, barkbubble) seamlessly visible!
    fn set_hide_vanilla_action_bar(&mut self, _hide: bool) {}
    /// Drains a live Redeemed Combat ON/OFF toggle requested from In-Game Options -> Mods.
    fn take_redeemed_combat_toggle(&mut self) -> Option<bool> {
        None
    }
    /// Drains a one-shot request from In-Game Options -> Redemption to open the Redemption settings menu.
    fn take_open_redemption_menu_request(&mut self) -> bool {
        false
    }
    /// Synchronizes live Redeemed Combat activation and pack availability into the overlay's
    /// Options -> Mods screen and `PlaySim` dynamic mode state.
    fn set_redeemed_combat_active(&mut self, _active: bool, _pack_available: bool) {}
    /// Tells the overlay whether Redeemed Action Combat is actively engaged with hostiles so
    /// vanilla turn-based combat queue / hostile target reticles stay cleanly suppressed while
    /// non-hostile doors, containers, terminals, mines, and NPCs stay 100% vanilla.
    fn set_redeemed_combat_engaged(&mut self, _engaged: bool) {}
    /// Syncs the count of active beneficial Redeemed buffs (Force Speed, Valor, Energy/Force Res,
    /// Stims, Overdrive) so the vanilla party portrait displays its blue up-arrow effect icon.
    fn set_redeemed_buff_count(&mut self, _count: u8) {}
    /// Syncs per-character active beneficial Redeemed buff counts `(sim_id, count)` so bottom-right
    /// party member portraits (e.g. Kreia receiving Force Chain from Exile, or vice versa) render
    /// their blue up-arrow effect indicators independently per creature.
    fn set_redeemed_buff_counts_by_id(&mut self, _counts: &[(u32, u8)]) {}
    /// Writes Redeemed Action Combat `(sim_id, current_hp, current_fp)` strictly to the tagged
    /// creature `sim_id` back in `tsl-sim` so party swaps NEVER write one character's vitals onto another!
    fn sync_pc_vitals(&mut self, _sim_id: u32, _hp: i16, _fp: i16) {}
    /// Writes Redeemed Action Combat live enemy HP back into `tsl-sim` so `F7` mid-fight
    /// preserves exact damage on damaged enemies.
    fn sync_enemy_hp(&mut self, _sim_id: u32, _hp: i16) {}
    /// True while a modal screen, dialogue, minigame, loading screen, cutscene, or blackout fade
    /// owns the viewport and any external combat HUD/input overlay must stay completely hidden.
    fn suppress_overlay_hud(&self) -> bool {
        false
    }
    /// Displays an ambient top-menu bark in KOTOR II's authentic `CSWGuiBarkBubble` (`barkbubble_p.gui`).
    fn show_bark(&mut self, _text: &str, _duration_s: f32) {}
    /// Uses a real medical/antidote/stimulant/repair inventory item (by lowercase resref) on the active party leader.
    fn use_medical_item(&mut self, _resref: &str) -> bool {
        false
    }
    /// Lays/uses a real mine/trap kit inventory item (by lowercase resref) at the active party leader's location.
    fn use_mine_item(&mut self, _resref: &str) -> bool {
        false
    }
    /// Consumes one real grenade item (by lowercase resref) from party/PC inventory when thrown in Redeemed Combat.
    fn consume_grenade_item(&mut self, _resref: &str) -> bool {
        false
    }
    /// Switches Mandalore's active implant (`1..=4`, updating `CANDEROUS_CUR_IMPLANT` and triggering
    /// KOTOR II's authentic `Act::Implant` / `a_swapimplant` callback).
    fn set_mandalore_implant(&mut self, _implant_idx: i8) -> bool {
        false
    }
    /// Consumes one use/charge from an equipped energy/melee shield in equipment `slot` (`0x80` Left Arm,
    /// `0x100` Right Arm, etc.) on the active party leader, destroying/unequipping it once all uses expire.
    fn consume_equipped_shield_charge(&mut self, _slot: u32) -> bool {
        false
    }
    /// Breaks active Stealth Mode on the controlled party leader (e.g. after failing an attack-from-stealth
    /// Stealth vs Awareness check).
    fn break_pc_stealth(&mut self) -> bool {
        false
    }
    /// Returns live `sim_id`s whose 3D transform/attacks are authoritatively driven by Telos
    /// subsystems (mounted swoop riders, `232tel` `DrdTank` boss) so `RedeemedPlaytest` keeps them
    /// targetable/damageable without overwriting their flight/boss transforms.
    fn telos_externally_piloted_sim_ids(&self) -> Vec<u32> {
        Vec::new()
    }
    /// Prewarms GPU pipelines, vertex buffers, and initial HUD textures before frame 0 so the
    /// first live gameplay frame does not stall compiling GUI shaders or uploading UI atlases.
    fn prewarm_renderer(&mut self, _device: &wgpu::Device, _queue: &wgpu::Queue, _format: wgpu::TextureFormat, _size: (u32, u32)) {}
    /// Draws over the frame on `target` (`size` pixels, `format`), with the brightness
    /// pass's exponent the frame got.
    fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::TextureView, format: wgpu::TextureFormat, size: (u32, u32), gamma: f32);
}

/// A screenshot's overlay pass: (device, queue, target, size).
pub type OverlayPass<'a> = &'a mut dyn FnMut(&wgpu::Device, &wgpu::Queue, &wgpu::TextureView, (u32, u32));

#[cfg(test)]
mod tests {
    /// The container's warp: SetMousePos(x, screen height - y - 1) back to the window's (x, y).
    #[test]
    fn a_warp_comes_back_to_the_guis_point() {
        assert_eq!(super::warp_position((640, 720 - 400 - 1), 720), (640, 400));
        assert_eq!(super::warp_position((0, 0), 600), (0, 599));
    }
}
