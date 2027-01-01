//! `redemption`: Project Redemption standalone renderer, viewer, and runtime host.

/// Default user-writable saves directory outside the game installation (read-in-place policy).
pub(crate) fn default_user_saves_dir() -> std::path::PathBuf {
    if let Ok(dir) = std::env::var("REDEMPTION_SAVES_DIR")
        && !dir.is_empty()
    {
        return std::path::PathBuf::from(dir);
    }
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA")
        && !local.is_empty()
    {
        return std::path::PathBuf::from(local).join("ProjectRedemption").join("saves");
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
        && !xdg.is_empty()
    {
        return std::path::PathBuf::from(xdg).join("project-redemption").join("saves");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return std::path::PathBuf::from(home).join(".local").join("share").join("project-redemption").join("saves");
    }
    std::env::temp_dir().join("project-redemption-saves")
}

/// Default user-writable configuration INI outside the game installation (read-in-place policy).
/// Seeds from the game install's `swkotor2.ini` on first run so existing settings carry over
/// without ever writing inside the Steam/GOG install folder.
pub(crate) fn default_user_ini_path(game: &std::path::Path) -> std::path::PathBuf {
    let path = if let Ok(p) = std::env::var("REDEMPTION_INI")
        && !p.is_empty()
    {
        std::path::PathBuf::from(p)
    } else {
        #[cfg(windows)]
        let base = std::env::var("LOCALAPPDATA")
            .ok()
            .filter(|s| !s.is_empty())
            .map(|local| std::path::PathBuf::from(local).join("ProjectRedemption").join("swkotor2.ini"));
        #[cfg(not(windows))]
        let base: Option<std::path::PathBuf> = None;
        base.or_else(|| {
            std::env::var("XDG_CONFIG_HOME")
                .ok()
                .filter(|s| !s.is_empty())
                .map(|xdg| std::path::PathBuf::from(xdg).join("project-redemption").join("swkotor2.ini"))
        })
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .filter(|s| !s.is_empty())
                .map(|home| std::path::PathBuf::from(home).join(".config").join("project-redemption").join("swkotor2.ini"))
        })
        .unwrap_or_else(|| std::env::temp_dir().join("project-redemption-swkotor2.ini"))
    };
    if !path.exists() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let seed = game.join("swkotor2.ini");
        if seed.is_file() {
            let _ = std::fs::copy(&seed, &path);
        }
    }
    path
}

mod gui;
mod double_click;
mod savegame;
mod gui_dialog;
mod dialog_camera_host;
mod dialog_host;
mod gui_gl;
mod gui_hud;
mod hud_frame;
mod hud_actions;
mod hud_target;
mod hud_builders_sim;
mod hud_apply;
mod gui_legal;
mod gui_pad;
#[allow(dead_code)] // the death sequence and the handlers' effects wait for a wiped-party message from the sim
mod gui_death;
mod death_sequence;
#[allow(dead_code)] // the summary's events, texts and effects wait for the client events
mod gui_summary;
#[allow(dead_code)] // the game's whole bar schedule, tested; the viewer's load shows two of its values
mod loadbar;
mod gui_load;
mod movie;
mod gui_credits;
mod gui_debug;
mod gui_demo;
mod gui_front;
#[allow(dead_code)] // the developer module list and the mods toggle are hidden controls: only their logic and tests are here
mod gui_mainmenu;
mod gui_titlemovies;
#[allow(dead_code)] // the Pazaak and HUD screens (other packages) call it
mod gui_tutorial;
mod tutorial_window;
mod script_box;
mod pause_by_combat;
mod gui_titlemusic;
mod intro;
mod movie_ini;
mod client_options;
mod options_effects;
mod gui_optcheck;
mod gui_options;
mod gui_optscreens;
mod gui_optmain;
mod gui_keymap;
mod display;
mod movie_player;
mod gui_menu;
mod gui_skillinfo;
mod equip_damage;
mod gui_equip;
mod gui_inventory;
mod gui_character;
mod gui_journal;
mod gui_screens;
mod feedback_play;
mod gui_party;
mod menu_data;
mod talk;
mod lipsync;
mod sound;
mod ui_audio;
mod play_input;
mod input_blocks;
mod frame_clock;
mod play_ui;
mod playsim;
mod telos_runtime;
mod gap_log;
mod control_follows_party;
mod walk_creatures;
mod newgame;
mod gui_scene;
mod gui_chargen;
mod gui_create;
mod gui_saveload;
mod gui_computer;
mod gui_bark;
mod gui_galaxy;
mod echo_map;
mod gui_letterbox;
mod gui_pause;
mod map_hider;
mod map_return;
mod gui_trade;
mod gui_pazaak;
mod gui_pazaak_screen;
mod gui_pazaak_standalone;
#[cfg(test)]
mod gui_pazaak_tests;
mod gui_upgrade;
mod gui_swoop_upgrade;
mod gui_upgrade_entry;
mod loadgame;
/// the game's load path run over the viewer's folders (load_lifted.rs over a WorldHost; cli-anim-saveload-quickload-3).
mod load_host;
mod saveslots;
mod redeemed_classes;
mod redeemed_gunfu;
mod redeemed_hud;
mod redeemed_playtest;
mod audit_dialogues;
mod audit_world;
mod coop;
mod coop_menu;
mod coop_net;
mod updater;

use std::path::PathBuf;
use std::process;

use glam::Vec3;
use tsl_render::area::{Area, ObjectKind, Placed};
use tsl_render::camera::Camera;
use tsl_render::follow::{AreaRays, CameraOptions, CameraStyle, FollowCamera, FollowInput};
use tsl_render::gpu::{FogMode, Gpu, Options};
use tsl_render::overlay::Overlay;
use tsl_render::player::{Arrival, PlayerController, Travel, World};
use tsl_sim::Thing;
use tsl_sim::transition::{self, Destination};
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};
use tsl_render::scene::Scene;
use tsl_render::window::{Play, Viewer};

const USAGE: &str = "\
usage: redemption [--game DIR] MODULE [options]
       redemption [--game DIR] --save SAVEDIR [options]
       redemption [--game DIR] --model NAME [options]
       redemption --convert IN.tga|IN.tpc|IN.dds OUT.png
       redemption --gui [SCREEN] [--size WxH] [--screenshot OUT.png] [--mouse X,Y]
       redemption --movie NAME [--size WxH] [--loop] [--screenshot OUT.png [--frame N|--time S]]
       redemption --input [STEPS] [--class N] [--pad NAME[:VVVV:PPPP]]
       redemption --version | --check-update | --update [--force]

Draws the area MODULE enters (rooms from its .lyt, lighting and fog from its .are, and the
placeables, doors and creatures of its .git), or one model (--model), in a window with a
free camera, or into a PNG with --screenshot.

--save draws the module a saved game is in as it was saved: its .git state (objects where
they were, doors open or shut), the player from module.ifo and the party members from
SAVEGAME.sav, with the camera behind the player (the save's own camera isn't stored).

options:
  --focus-pause              with --play: pause while the window is in the background. Off by
                             default; swkotor2.ini [Game Options] PauseOnFocusLoss=1 turns it
                             on too, and TSL_FOCUS_PAUSE=1 or =0 overrides both
  --no-pad                   with --play: disable controller input (gilrs); --drive also takes
                             pad=LX/LY[/RX/RY]; --gui padhelp[:ps] and padmenu[:ROW[:COL]] show
                             controller help/menu panels
  --play                     walk the player over the area's walkmesh (the saved player, or a
                             stand-in at the module's entry point), the camera following
  --travel TAG               with --play: step into the transition trigger or door tagged TAG
  --save-to DIR              with --save and --play: F4 saves the game into DIR (outside the
                             game installation), overwritten each time
  --ini FILE                 with --play: configuration .ini read and written by options screens;
                             default: per-user app data swkotor2.ini seeded read-only from the install
  --saves DIR                with --save and --play --scripts: folder Load Game and Save Game
                             list and write (default: REDEMPTION_SAVES_DIR or per-user app data
                             saves folder outside the game install); F4 quicksaves and F5
                             quickloads; --drive takes save=NAME, save=SLOT/NAME, load=SLOT,
                             quicksave and quickload
  --save-now                 with --save-to: save at once and exit, without a window
  --drive KEYS:SECONDS,...   with --play: script keyboard/camera/HUD/action steps at 30 fps
                             before --screenshot
  --screenshot OUT.png       render one frame to OUT.png and exit
  --camera x,y,z,yaw,pitch   camera position; yaw degrees from +X toward +Y, pitch up
  --look x,y,z,tx,ty,tz      camera at x,y,z looking at tx,ty,tz
  --game-camera x,y,z,w,qx,qy,qz
                             camera position and orientation quaternion (w,x,y,z)
  --size WxH                 image or window size (default 1280x720)
  --fov DEGREES              vertical field of view (default: the area's camera style, 55)
  --near N, --far F          clip planes (default 0.1 and 5000)
  --yaw DEGREES              with --play: initial follow camera yaw (degrees CCW from +X)
  --time SECONDS             animation time (default 0)
  --anim NAME                animation for --model (default pause1, else the model's first)
  --room-time SECONDS        room animloop clock, apart from --time
  --state FILE.json          scene state sidecar JSON to pose objects and room clocks
  --vfx SPEC[,SPEC]          visual effects (visualeffects.2da rows); TSL_VFX_TRACE=1 traces
  --vfx-ms MS                how long effects run before --screenshot (default 300)
  --rooms-only               leave out placeables, doors and creatures
  --powered                  lightsabers ignited, as in combat (default: off)
  --no-weather               leave out area rain, snow and lightning
  --no-lightning             suppress random weather lightning flashes
  --fog game|off|flat        fog mode (default: game; `on` is the same)
  --gpu-class amd|no-nv2x    shader path selection (default: amd)
  --gamma E                  brightness pass exponent (default: from swkotor2.ini Brightness)
  --samples N                multisampling, 1 or 4 (default: 4)
  --glow on|off              frame-buffer glow pass (default: on unless ini Frame Buffer=0)
  --soft-shadows on|off      soft shadows blur pass (default: from ini Soft Shadows)
  --effect NAME[,NAME]       frame-buffer effects (motion-blur, scan-noise, distortion, or
                             videoeffects.2da label / row:N)
  --texture-pack NAME        swpc_tex_tpa (default), swpc_tex_tpb or swpc_tex_tpc
  --resources DIR            overlay folder searched ahead of the game install (modules/,
                             override/); repeatable
  --redeemed-pack FILE       opt-in Project Redemption combat animation pack manifest
                             (`redeemed_anim.toml`): splices `[[clip_pack]]` supermodels,
                             enables smoothstep locomotion, branching combos, DEX-scaled evades,
                             Force powers, sparring arena, diegetic HUD, radial style wheel,
                             and 7-tab combat overlay. Toggle ON/OFF live from Main Menu or
                             In-Game Options -> Mods (or press F7 in-game). Preview standalone
                             with `--gui redeemed_controls [--redeemed-pack FILE] [--tab ...]`.
  --no-redeemed              disable automatic Redeemed Combat pack discovery (strict vanilla)
  --arena                    jump straight into the Dantooine 601dan Redeemed Combat Arena
                             (equivalent to `601dan --play --scripts --sound` with Redeemed ON)
  --swoop-race [TRACK]       launch native 3D NASCAR-style Swoop Circuit Racing directly
                             (telos, dantooine, onderon, or narshaddaa; supports --screenshot)
  --starfighter [MISSION]    launch native 3D Jedi Starfighter Space Combat directly (alias:
                             --space-mission; telos, onderon, peragus, republic, dxun, nar,
                             hutt, exchange, unknown, or all; add --cockpit; supports --screenshot)
  --space-board [MISSION]    launch the playable Pirate Cargo Freighter Boarding Module directly
                             (default: telos; also nar, hutt; supports --board-shot MODE and
                             --screenshot OUT.png)
  --space-quest [MISSION]    launch any mission's post-sortie Questgiver Ending Dialogue scene
                             directly (all 9 missions; supports --screenshot OUT.png)
  --board-shot MODE          with --space-board --screenshot: QA shot preset (umbilical, party,
                             cockpit, cargo, forcesight, skirmish)
  --quest-shot MODE          with --space-quest --screenshot: QA beat preset (opening, probe,
                             reaction, closing)
  --swg-dir DIR              optional read-in-place Star Wars Galaxies local install directory
                             (.tre / IFF / DDS catalog mount; zero bundled proprietary files)
  --dx12                     force wgpu DirectX 12 GPU backend (Windows & Xbox Series X|S Dev Mode)
  --xbox-dev                 enable Xbox Series X|S Dev Mode preset (DX12 + 16:9 console gamepad)
  --record-dir DIR           with --play and --drive: render 30fps driven frames to
                             DIR/frame_0000.png, ... headlessly and exit cleanly
  --record-stride N          with --record-dir: save every N-th driven frame (default 1)
  --info                     print what was loaded and missing
  --scripts                  run module/save scripts and simulation alongside the viewer
  --client match|messages    with --play --scripts (or --talk): scene sync mode (`match` default
                             or `messages`; TSL_CLIENT overrides when omitted)
  --seed N                   with --play --scripts (or --talk): simulation RNG seed
  --coop-host [PORT]         host a co-op game (TCP PORT, default 5121); friends join via Server Browser or --coop-join
  --coop-join HOST[:PORT]    play in a co-op host's game (without --save, the host's game is downloaded)
  --coop-bic FILE            guest's custom CharGen .bic (spawned as extra party member until companions join)
  --coop-name NAME           the name the other co-op players see
  --coop-lobby NAME          lobby title broadcast on LAN and to the master lobby directory
  --coop-password SECRET     password required to join (verified by SHA-256 hash; never broadcast in plaintext)
  --coop-no-hotjoin          start host with hotjoin locked (toggle live in-game with F8)
  --coop-lan-only            only broadcast on LAN/VPN (do not register with the public master directory)
  --coop-no-upnp             disable automatic UPnP IGD router port forwarding while hosting
  --coop-directory URL       public master lobby directory URL (http:// or https://)
  --coop-max-players N       maximum players allowed in the lobby (2..=4, default 3)
  --bench N                  render N animated frames offscreen and print frame time
  --sound                    play area music, ambience, sound objects, voice-over and GUI audio
                             (TSL_AUDIO_DEBUG=1 logs; TSL_AUDIO_NULL=1 runs headless)
  --bic FILE                 start a new game with character file FILE at module 001ebo
  --talk TAG                 start a conversation with object tagged TAG
  --window                   with --talk: show the conversation window instead of terminal stdin

--convert writes an image file (TGA/TPC/DDS) as PNG.

The game data folder is discovered read-only from --game DIR, REDEMPTION_GAME_DIR, TSL_GAME_DIR,
Steam libraries, or default GOG install paths.

Window controls: right mouse drag looks; W/A/S/D move, Q/E down/up, Shift faster;
P prints the camera; F12 saves redemption-N.png; Space pauses animation; Esc quits.
With --play: W/S and Z/C move, A/D turn camera, right-drag looks, Tab toggles free camera,
E uses doors/talks, G pathfinds to next waypoint, F4 saves (--save-to / --saves).

Copyright (c) 2026 Project Redemption Contributors. Provided AS IS, without warranty.
Licensed under PR-SCL v1.0 or later (including Section 1); see LICENSE for terms and source.";

struct Args {
    game: Option<PathBuf>,
    module: Option<String>,
    model: Option<String>,
    save: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    camera: Option<Camera>,
    width: u32,
    height: u32,
    fov: Option<f32>,
    near: Option<f32>,
    far: Option<f32>,
    yaw: Option<f32>,
    time: f32,
    anim: Option<String>,
    objects: bool,
    fog: FogMode,
    gamma: Option<f32>,
    /// `--gpu-class amd|nv2x` (src/render_states.rs): the NV2x-level branches stay unused unless asked.
    gpu_class: tsl_render::render_states::GpuClass,
    glow: Option<bool>,
    /// `--soft-shadows on|off` (render_options.rs `soft_shadows_drawn` from the ini when not given).
    soft_shadows: Option<bool>,
    /// `--effect NAME[,NAME]`: frame-buffer effects for the screenshot (src/effects.rs).
    effects: Vec<String>,
    samples: u32,
    texture_pack: String,
    info: bool,
    bench: Option<u32>,
    play: bool,
    /// --no-pad: no controller (gamepad.rs), with --play.
    no_pad: bool,
    /// --focus-pause: pause the game while the window is in the background (focus.rs `pause_setting`).
    focus_pause: bool,
    scripts: bool,
    powered: bool,
    /// --no-weather, --no-lightning.
    weather: bool,
    lightning: bool,
    travel: Option<String>,
    save_to: Option<PathBuf>,
    /// --saves DIR: the saves folder the save and load screen lists and writes (default: the
    /// install's saves folder; F4 quicksaves into it when the flag is given, F5 quick loads from it).
    saves: Option<PathBuf>,
    /// --ini FILE: the swkotor2.ini the options screens write when the options screen closes (
    /// "Options screens"); the options are read from it too. Without it they are read from the install's
    /// ini and kept for the session: the player's own file is never written unasked.
    ini: Option<PathBuf>,
    /// --save-now: F4 at once, without a window (to test the save path unattended).
    save_now: bool,
    drive: Vec<(String, f32)>,
    sound: bool,
    talk: Option<String>,
    window: bool,
    /// --bic FILE: a new game's character file.
    bic: Option<PathBuf>,
    /// --state FILE: the game's scene state at a capture (scene_state.rs).
    state: Option<PathBuf>,
    /// --room-time S: the rooms' animloop clock, apart from --time.
    room_time: Option<f32>,
    /// --vfx SPEC[,SPEC]: visual effects put on objects (src/vfx.rs), and --vfx-ms: how long
    /// they run before a screenshot.
    vfx: Vec<String>,
    vfx_ms: f32,
    /// --client match|messages (playsim.rs `ClientMode`): None when not given (TSL_CLIENT, else match).
    client: Option<playsim::ClientMode>,
    /// --seed N (playsim.rs `set_play_seed`): the server's dice seed; None when not given (the load's 0).
    seed: Option<u32>,
    /// --redeemed-pack MANIFEST.toml: opt-in Project Redemption combat pack & live playtest controller.
    redeemed_pack: Option<PathBuf>,
    /// --no-redeemed: disable automatic Redeemed Combat pack discovery (strict vanilla).
    no_redeemed: bool,
    /// --arena / -arena: jump straight into Dantooine 601dan Redeemed Combat Arena.
    arena: bool,
    /// --record-dir DIR: render 30fps --drive frames into DIR/frame_0000.png, ... headlessly.
    record_dir: Option<PathBuf>,
    /// --record-stride N: save every N-th frame during --record-dir (default 1).
    record_stride: u32,
    /// --coop-host [PORT]: host a co-op game on this TCP port (coop.rs).
    coop_host: Option<u16>,
    /// --coop-join HOST[:PORT]: play in a co-op host's game (without --save, its game is downloaded first).
    coop_join: Option<String>,
    /// --coop-bic FILE: guest's CharGen .bic character (spawned as extra party member if host has no free companion).
    coop_bic: Option<PathBuf>,
    /// --coop-name NAME: the name the other players see.
    coop_name: Option<String>,
    /// --coop-lobby NAME: lobby title announced in the LAN/online server browser.
    coop_lobby: Option<String>,
    /// --coop-password SECRET: lobby password (host requires it; guest sends its SHA-256 hash).
    coop_password: Option<String>,
    /// --coop-no-hotjoin: start with hotjoin locked (toggle live anytime with F8).
    coop_no_hotjoin: bool,
    /// --coop-lan-only: advertise on LAN/VPN only, not the public master directory.
    coop_lan_only: bool,
    /// --coop-no-upnp: disable automatic UPnP IGD port forwarding.
    coop_no_upnp: bool,
    /// --coop-directory URL: master lobby directory base URL (`http://...` or `https://...`).
    coop_directory: Option<String>,
    /// --coop-max-players N: maximum player slots in the lobby (2..=4, default 3).
    coop_max_players: Option<u8>,
    /// --swoop-race [TRACK[:master|:apex]]: standalone native 3D NASCAR swoop race launch.
    swoop_race: Option<(tsl_sim::phase_d::SwoopTrack, tsl_sim::phase_d::SwoopLeague)>,
    /// --starfighter / --space-mission [MISSION|all]: standalone native 3D space combat launch (or full 9-mission gauntlet!).
    starfighter: Option<tsl_sim::phase_d::StarfighterMission>,
    starfighter_gauntlet: bool,
    /// --space-board [MISSION]: standalone playable Pirate Cargo Freighter boarding module launch.
    space_board: Option<tsl_sim::phase_d::StarfighterMission>,
    /// --space-quest [MISSION]: standalone post-mission Questgiver Ending Dialogue launch.
    space_quest: Option<tsl_sim::phase_d::StarfighterMission>,
    /// --board-shot MODE: optional QA shot mode (`umbilical`, `party`, `cockpit`, `cargo`, `forcesight`, `skirmish`).
    board_shot: Option<String>,
    /// --quest-shot MODE: optional QA beat preset (`opening`, `probe`, `reaction`, `closing`).
    quest_shot: Option<String>,
    /// --cockpit: start space combat directly inside the 3D Ebon Hawk Cockpit View.
    cockpit: bool,
    /// --swg-dir DIR: optional read-in-place local Star Wars Galaxies .tre archive directory.
    swg_dir: Option<PathBuf>,
    /// --dx12: force DirectX 12 GPU backend via WGPU_BACKEND.
    dx12: bool,
    /// --xbox-dev: Xbox Series X|S Dev Mode preset (DX12 + console gamepad focus).
    xbox_dev: bool,
    /// --resources DIR (repeatable): overlay directories recorded for hot-reload relaunch parity.
    resources: Vec<PathBuf>,
    /// --hot-reload-resume: skip optional load-screen click-gate after a live hot-reload reboot.
    hot_reload_resume: bool,
}

fn parse_args() -> Result<Args, String> {
    parse_args_from(std::env::args().skip(1))
}

fn parse_args_from<I: IntoIterator<Item = String>>(raw_args: I) -> Result<Args, String> {
    let mut args = Args {
        game: tsl_render::discover_install(),
        module: None,
        model: None,
        save: None,
        screenshot: None,
        camera: None,
        width: 1280,
        height: 720,
        fov: None,
        near: None,
        far: None,
        yaw: None,
        time: 0.0,
        gpu_class: tsl_render::render_states::GpuClass::default(),
        anim: None,
        objects: true,
        fog: FogMode::Game,
        gamma: None,
        glow: None,
        soft_shadows: None,
        effects: Vec::new(),
        samples: 4,
        texture_pack: DEFAULT_TEXTURE_PACK.to_string(),
        info: false,
        bench: None,
        play: false,
        no_pad: false,
        focus_pause: false,
        scripts: false,
        powered: false,
        weather: true,
        lightning: true,
        travel: None,
        save_to: None,
        saves: None,
        ini: None,
        save_now: false,
        drive: Vec::new(),
        sound: false,
        talk: None,
        window: false,
        bic: None,
        state: None,
        room_time: None,
        vfx: Vec::new(),
        vfx_ms: 300.0,
        client: None,
        seed: None,
        redeemed_pack: None,
        no_redeemed: false,
        arena: false,
        record_dir: None,
        record_stride: 1,
        coop_host: None,
        coop_join: None,
        coop_bic: None,
        coop_name: None,
        coop_lobby: None,
        coop_password: None,
        coop_no_hotjoin: false,
        coop_lan_only: false,
        coop_no_upnp: false,
        coop_directory: None,
        coop_max_players: None,
        swoop_race: None,
        starfighter: None,
        starfighter_gauntlet: false,
        space_board: None,
        space_quest: None,
        board_shot: None,
        quest_shot: None,
        cockpit: false,
        swg_dir: None,
        dx12: false,
        xbox_dev: false,
        resources: Vec::new(),
        hot_reload_resume: false,
    };
    let mut it = raw_args.into_iter().peekable();
    let number = |v: Option<String>, what: &str| -> Result<f32, String> {
        v.ok_or(format!("{what} needs a value"))?.parse().map_err(|e| format!("{what}: {e}"))
    };
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--game" => args.game = Some(PathBuf::from(it.next().ok_or("--game needs a folder")?)),
            "--model" => args.model = Some(it.next().ok_or("--model needs a name")?),
            "--save" => args.save = Some(PathBuf::from(it.next().ok_or("--save needs a save folder")?)),
            "--screenshot" => args.screenshot = Some(PathBuf::from(it.next().ok_or("--screenshot needs a file")?)),
            "--camera" => args.camera = Some(Camera::parse(&it.next().ok_or("--camera needs x,y,z,yaw,pitch")?)?),
            "--look" => {
                let text = it.next().ok_or("--look needs x,y,z,tx,ty,tz")?;
                let v: Vec<f32> = text.split(',').map(|n| n.trim().parse()).collect::<Result<_, _>>().map_err(|e| format!("--look: {e}"))?;
                let [x, y, z, tx, ty, tz] = v[..] else { return Err("--look needs x,y,z,tx,ty,tz".into()) };
                args.camera = Some(Camera::looking_at(Vec3::new(x, y, z), Vec3::new(tx, ty, tz)));
            }
            "--game-camera" => {
                let text = it.next().ok_or("--game-camera needs x,y,z,w,qx,qy,qz")?;
                let v: Vec<f32> = text.split(',').map(|n| n.trim().parse()).collect::<Result<_, _>>().map_err(|e| format!("--game-camera: {e}"))?;
                let [x, y, z, w, qx, qy, qz] = v[..] else { return Err("--game-camera needs x,y,z,w,qx,qy,qz".into()) };
                args.camera = Some(Camera::from_game(Vec3::new(x, y, z), w, qx, qy, qz));
            }
            "--size" => {
                let text = it.next().ok_or("--size needs WxH")?;
                let (w, h) = text.split_once(['x', 'X']).ok_or("--size wants WxH")?;
                args.width = w.parse().map_err(|e| format!("--size: {e}"))?;
                args.height = h.parse().map_err(|e| format!("--size: {e}"))?;
            }
            "--fov" => args.fov = Some(number(it.next(), "--fov")?),
            "--near" => args.near = Some(number(it.next(), "--near")?),
            "--far" => args.far = Some(number(it.next(), "--far")?),
            "--yaw" => args.yaw = Some(number(it.next(), "--yaw")?),
            "--time" => args.time = number(it.next(), "--time")?,
            "--anim" => args.anim = Some(it.next().ok_or("--anim needs a name")?),
            "--rooms-only" => args.objects = false,
            "--fog" => {
                args.fog = match it.next().as_deref() {
                    Some("on" | "game") => FogMode::Game,
                    Some("off") => FogMode::Off,
                    Some("flat") => FogMode::FlatOnly,
                    other => return Err(format!("--fog wants game, off or flat, got {other:?}")),
                }
            }
            "--gamma" => args.gamma = Some(number(it.next(), "--gamma")?),
            "--gpu-class" => {
                let name = it.next().ok_or("--gpu-class needs amd or no-nv2x")?;
                args.gpu_class = tsl_render::render_states::GpuClass::parse(&name).ok_or_else(|| format!("--gpu-class wants amd or no-nv2x, got {name}"))?;
            }
            "--samples" => args.samples = number(it.next(), "--samples")? as u32,
            "--glow" => {
                args.glow = match it.next().as_deref() {
                    Some("on") => Some(true),
                    Some("off") => Some(false),
                    _ => return Err("--glow takes on or off".into()),
                }
            }
            "--soft-shadows" => {
                args.soft_shadows = match it.next().as_deref() {
                    Some("on") => Some(true),
                    Some("off") => Some(false),
                    _ => return Err("--soft-shadows takes on or off".into()),
                }
            }
            "--effect" => args.effects.extend(it.next().ok_or("--effect needs a name")?.split(',').filter(|n| !n.is_empty()).map(str::to_string)),
            "--texture-pack" => args.texture_pack = it.next().ok_or("--texture-pack needs a name")?,
            "--resources" => {
                let dir = PathBuf::from(it.next().ok_or("--resources needs a folder")?);
                tsl_resman::add_overlay(dir.clone());
                args.resources.push(dir);
            }
            "--hot-reload-resume" => args.hot_reload_resume = true,
            "--redeemed-pack" => {
                let pack_path = PathBuf::from(it.next().ok_or("--redeemed-pack needs a manifest file")?);
                mount_redeemed_pack_overlay(&pack_path);
                args.redeemed_pack = Some(pack_path);
            }
            "--no-redeemed" => args.no_redeemed = true,
            "--arena" | "-arena" => {
                args.arena = true;
                if args.module.is_none() {
                    args.module = Some("601dan".to_string());
                }
                args.play = true;
                args.scripts = true;
                args.sound = true;
            }
            "--swoop-race" => {
                let mut track = tsl_sim::phase_d::SwoopTrack::NarShaddaaGrandPrix;
                let mut league = tsl_sim::phase_d::SwoopLeague::Standard;
                if let Some(raw) = it.peek().cloned() {
                    let (t_part, l_part) = raw.split_once(':').unwrap_or((raw.as_str(), ""));
                    if let Some(t) = tsl_sim::phase_d::SwoopTrack::from_name(t_part) {
                        let _ = it.next();
                        track = t;
                        if let Some(l) = tsl_sim::phase_d::SwoopLeague::from_name(l_part) {
                            league = l;
                        }
                    } else if let Some(l) = tsl_sim::phase_d::SwoopLeague::from_name(&raw) {
                        let _ = it.next();
                        league = l;
                    }
                }
                if let Some(flag) = it.peek().map(String::as_str) {
                    if flag == "--master" {
                        let _ = it.next();
                        league = tsl_sim::phase_d::SwoopLeague::Master;
                    } else if flag == "--apex" {
                        let _ = it.next();
                        league = tsl_sim::phase_d::SwoopLeague::Apex;
                    }
                }
                args.swoop_race = Some((track, league));
            }
            "--starfighter" | "--space-combat" | "--space-mission" => {
                if it.peek().is_some_and(|s| s.eq_ignore_ascii_case("all") || s.eq_ignore_ascii_case("gauntlet")) {
                    let _ = it.next();
                    args.starfighter_gauntlet = true;
                    args.starfighter = Some(tsl_sim::phase_d::StarfighterMission::TelosExchangeAmbush);
                } else {
                    let next = it.peek().and_then(|s| tsl_sim::phase_d::StarfighterMission::from_name(s));
                    let mission = if let Some(m) = next {
                        let _ = it.next();
                        m
                    } else {
                        tsl_sim::phase_d::StarfighterMission::UnknownRegionsVanguard
                    };
                    args.starfighter = Some(mission);
                }
            }
            "--space-board" => {
                let mission = if let Some(m) = it.peek().and_then(|s| tsl_sim::phase_d::StarfighterMission::from_name(s)) {
                    let _ = it.next();
                    m
                } else {
                    tsl_sim::phase_d::StarfighterMission::TelosExchangeAmbush
                };
                args.space_board = Some(mission);
            }
            "--space-quest" => {
                let mission = if let Some(raw) = it.peek()
                    && !raw.starts_with("--")
                {
                    let val = it.next().unwrap();
                    tsl_sim::phase_d::StarfighterMission::from_name(&val).ok_or_else(|| {
                        format!(
                            "--space-quest unknown mission {val:?} (valid: telos, onderon, peragus, republic, dxun, nar, hutt, exchange, unknown)"
                        )
                    })?
                } else {
                    tsl_sim::phase_d::StarfighterMission::TelosExchangeAmbush
                };
                args.space_quest = Some(mission);
            }
            "--board-shot" => {
                args.board_shot = Some(it.next().ok_or("--board-shot needs a mode (umbilical, party, cockpit, cargo, forcesight, skirmish)")?);
            }
            "--quest-shot" => {
                args.quest_shot = Some(it.next().ok_or("--quest-shot needs a mode (opening, probe, reaction, closing)")?);
            }
            "--cockpit" => args.cockpit = true,
            "--swg-dir" => {
                args.swg_dir = Some(PathBuf::from(it.next().ok_or("--swg-dir needs a directory")?));
            }
            "--dx12" => args.dx12 = true,
            "--xbox-dev" => {
                args.xbox_dev = true;
                args.dx12 = true;
            }
            "--record-dir" => args.record_dir = Some(PathBuf::from(it.next().ok_or("--record-dir needs a directory")?)),
            "--record-stride" => {
                let n = number(it.next(), "--record-stride")? as u32;
                if n == 0 {
                    return Err("--record-stride must be >= 1".into());
                }
                args.record_stride = n;
            }
            "--info" => args.info = true,
            "--play" => args.play = true,
            "--no-pad" => args.no_pad = true,
            "--focus-pause" => args.focus_pause = true,
            "--scripts" => args.scripts = true,
            "--powered" => args.powered = true,
            "--no-weather" => args.weather = false,
            "--no-lightning" => args.lightning = false,
            "--sound" => args.sound = true,
            "--travel" => args.travel = Some(it.next().ok_or("--travel needs a tag")?.to_ascii_lowercase()),
            "--talk" => args.talk = Some(it.next().ok_or("--talk needs a tag")?),
            "--window" => args.window = true,
            "--bic" => args.bic = Some(PathBuf::from(it.next().ok_or("--bic needs a character file")?)),
            "--state" => args.state = Some(PathBuf::from(it.next().ok_or("--state needs a file")?)),
            "--room-time" => args.room_time = Some(number(it.next(), "--room-time")?),
            "--vfx" => args.vfx.extend(it.next().ok_or("--vfx needs ROW[@TAG][,...]")?.split(',').map(str::to_string)),
            "--vfx-ms" => args.vfx_ms = number(it.next(), "--vfx-ms")?,
            "--client" => {
                let text = it.next().ok_or("--client needs match or messages")?;
                args.client = Some(playsim::ClientMode::parse(&text).ok_or_else(|| format!("--client wants match or messages, got {text}"))?);
            }
            "--seed" => {
                let text = it.next().ok_or("--seed needs a number")?;
                args.seed = Some(text.trim().parse::<u32>().map_err(|_| format!("--seed wants a number, got {text}"))?);
            }
            "--save-to" => args.save_to = Some(PathBuf::from(it.next().ok_or("--save-to needs a folder")?)),
            "--saves" => args.saves = Some(PathBuf::from(it.next().ok_or("--saves needs a folder")?)),
            "--ini" => args.ini = Some(PathBuf::from(it.next().ok_or("--ini needs a file")?)),
            "--save-now" => args.save_now = true,
            "--drive" => {
                for part in it.next().ok_or("--drive needs KEYS:SECONDS,...")?.split(',') {
                    // The UI's steps (play_ui.rs): shot=FILE, travel=TAG, mouse=X;Y, click, a key.
                    if part.contains('=') || !part.contains(':') {
                        let (keys, secs) = match part.rsplit_once(':') {
                            Some((k, s)) if s.parse::<f32>().is_ok() => (k, s.parse().unwrap_or(0.0)),
                            _ => (part, 0.0),
                        };
                        args.drive.push((keys.replace(';', ","), secs));
                        continue;
                    }
                    let (keys, secs) = part.split_once(':').ok_or("--drive: KEYS:SECONDS")?;
                    args.drive.push((keys.to_ascii_lowercase(), secs.parse().map_err(|_| "--drive: seconds")?));
                }
            }
            "--bench" => args.bench = Some(number(it.next(), "--bench")? as u32),
            "--coop-host" => {
                let port = match it.peek().and_then(|v| v.parse::<u16>().ok()) {
                    Some(p) => {
                        it.next();
                        p
                    }
                    None => tsl_session::coop::DEFAULT_PORT,
                };
                args.coop_host = Some(port);
            }
            "--coop-join" => args.coop_join = Some(it.next().ok_or("--coop-join needs HOST[:PORT]")?),
            "--coop-bic" => args.coop_bic = Some(PathBuf::from(it.next().ok_or("--coop-bic needs a .bic character file")?)),
            "--coop-name" => args.coop_name = Some(it.next().ok_or("--coop-name needs a name")?),
            "--coop-lobby" => args.coop_lobby = Some(it.next().ok_or("--coop-lobby needs a lobby name")?),
            "--coop-password" => args.coop_password = Some(it.next().ok_or("--coop-password needs a password")?),
            "--coop-no-hotjoin" => args.coop_no_hotjoin = true,
            "--coop-lan-only" => args.coop_lan_only = true,
            "--coop-no-upnp" => args.coop_no_upnp = true,
            "--coop-directory" => args.coop_directory = Some(it.next().ok_or("--coop-directory needs a URL")?),
            "--coop-max-players" => {
                let n: u8 = it.next().ok_or("--coop-max-players needs a number")?.parse().map_err(|e| format!("--coop-max-players: {e}"))?;
                args.coop_max_players = Some(n.clamp(2, 4));
            }
            "-h" | "--help" => return Err(String::new()),
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            other => args.module = Some(other.to_ascii_lowercase()),
        }
    }
    if !args.no_redeemed
        && args.redeemed_pack.is_none()
        && let Some(env_pack) = std::env::var_os("REDEMPTION_REDEEMED_PACK").filter(|v| !v.is_empty())
    {
        let pack_path = PathBuf::from(env_pack);
        mount_redeemed_pack_overlay(&pack_path);
        args.redeemed_pack = Some(pack_path);
    }
    if args.bic.is_some() && args.module.is_none() && args.save.is_none() {
        args.module = Some(newgame::FIRST_MODULE.to_string());
    }
    // Co-op: the game is played (--play --scripts); a guest draws the host's game from its own
    // passive simulation (the match client), keeps its saves apart, and without a save of the
    // host's game downloads one first (coop.rs).
    if args.coop_host.is_some() && args.coop_join.is_some() {
        return Err("--coop-host and --coop-join: one or the other".into());
    }
    if args.coop_host.is_some() || args.coop_join.is_some() {
        args.play = true;
        args.scripts = true;
    }
    if let Some(address) = args.coop_join.clone() {
        args.client = Some(playsim::ClientMode::Match);
        if args.saves.is_none() {
            args.saves = Some(coop::guest_saves_dir());
        }
        if args.save.is_none() {
            let game = args.game.clone().ok_or("compatible game data not found; use --game DIR")?;
            let name = args.coop_name.clone().unwrap_or_else(coop::default_name);
            let password = args.coop_password.as_deref().unwrap_or("");
            let dl = coop::download(&game, &address, &name, password, &|line| println!("coop: {line}"))?;
            args.save = Some(dl.save);
        }
    }
    if !matches!(args.samples, 1 | 4) {
        return Err("--samples must be 1 or 4".into());
    }
    if args.module.is_none()
        && args.model.is_none()
        && args.save.is_none()
        && args.swoop_race.is_none()
        && args.starfighter.is_none()
        && args.space_board.is_none()
        && args.space_quest.is_none()
    {
        return Err(String::new());
    }
    if args.play && args.module.is_none() && args.save.is_none() {
        return Err("--play needs a MODULE or --save".into());
    }
    if args.talk.is_some() && args.module.is_none() && args.save.is_none() {
        return Err("--talk needs a MODULE or --save".into());
    }
    if args.save_to.is_some() && (args.save.is_none() || !args.play) {
        return Err("--save-to needs --save SAVEDIR and --play".into());
    }
    if args.save_now && args.save_to.is_none() {
        return Err("--save-now needs --save-to DIR".into());
    }
    Ok(args)
}

/// Auto-mounts the parent directory of a `--redeemed-pack` manifest as a `tsl_resman` overlay
/// so `<pack_dir>/override/*.wav` (e.g. `pr_fd_bark_*.wav`) always loads via `Sound::open` ->
/// `add_overlay_overrides` strictly before audio/resource initialization.
fn mount_redeemed_pack_overlay(pack_path: &std::path::Path) {
    let pack_dir = if pack_path.is_dir() {
        pack_path.to_path_buf()
    } else {
        pack_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    };
    if !tsl_resman::overlays().iter().any(|d| d == &pack_dir) {
        tsl_resman::add_overlay(pack_dir);
    }
}

fn install_crash_log_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(parent) = default_user_saves_dir().parent() {
            let _ = std::fs::create_dir_all(parent);
            let log_path = parent.join("crash.log");
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let bt = std::backtrace::Backtrace::force_capture();
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
                use std::io::Write;
                let _ = writeln!(f, "=== PANIC at unix:{secs} ===\n{info}\n{bt}\n");
            }
        }
        default_hook(info);
    }));
}

fn main() {
    install_crash_log_hook();
    let raw: Vec<String> = std::env::args().skip(1).collect();
    // Bare launch (`redemption.exe` with no arguments or only `--no-update`): boot straight into
    // the Main Menu with sound (skipping slow multi-window intro movies/legal screen so startup
    // takes < 2 seconds; pass `--gui mainmenu --intro` or click Movies to replay studio logos).
    if raw.is_empty() || (raw.len() == 1 && raw[0] == "--no-update") {
        let mut defaults: Vec<String> = vec!["--gui".into(), "mainmenu".into(), "--sound".into(), "--no-intro".into()];
        if raw.iter().any(|a| a == "--no-update") {
            defaults.push("--no-update".into());
        }
        let result = gui::main(&defaults);
        ui_audio::uninstall();
        if let Err(e) = result {
            eprintln!("{e}");
            tsl_render::show_error_dialog("Project Redemption — Unable to Start", &e);
            process::exit(1);
        }
        return;
    }
    if raw.first().map(String::as_str).is_some_and(|a| a == "--version" || a == "-V") {
        println!("{}", updater::version_banner());
        return;
    }
    if raw.iter().any(|a| a == "--check-update") {
        let force = raw.iter().any(|a| a == "--force");
        match updater::check_latest(force) {
            Ok(updater::CheckOutcome::UpToDate { local_version, latest_tag }) => {
                println!("{} — up to date (installed v{}, latest {latest_tag})", updater::version_banner(), local_version.trim_start_matches(['v', 'V']));
                return;
            }
            Ok(updater::CheckOutcome::Available(offer)) => {
                let mb = offer.zip_size as f64 / (1024.0 * 1024.0);
                println!(
                    "Update available: {} ({:.1} MB, installed v{}, sha256:{})",
                    offer.remote_tag,
                    mb,
                    offer.local_version.trim_start_matches(['v', 'V']),
                    offer.zip_sha256
                );
                println!("Run `redemption.exe --update` to download, verify, and install automatically.");
                process::exit(10);
            }
            Err(e) => {
                eprintln!("update check failed: {e}");
                process::exit(1);
            }
        }
    }
    if raw.iter().any(|a| a == "--update") {
        let force = raw.iter().any(|a| a == "--force");
        match updater::check_latest(force) {
            Ok(updater::CheckOutcome::UpToDate { local_version, latest_tag }) => {
                println!("{} — already up to date (installed v{}, latest {latest_tag}). Pass --force to reinstall.", updater::version_banner(), local_version.trim_start_matches(['v', 'V']));
                return;
            }
            Ok(updater::CheckOutcome::Available(offer)) => {
                println!("Installing {} (sha256:{})...", offer.remote_tag, offer.zip_sha256);
                if let Err(e) = updater::launch_self_update(&offer) {
                    eprintln!("update failed: {e}");
                    tsl_render::show_error_dialog("Project Redemption — Update Failed", &e);
                    process::exit(1);
                }
                return;
            }
            Err(e) => {
                eprintln!("update check failed: {e}");
                tsl_render::show_error_dialog("Project Redemption — Update Check Failed", &e);
                process::exit(1);
            }
        }
    }
    if raw.first().map(String::as_str).is_some_and(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return;
    }
    if raw.first().map(String::as_str) == Some("--convert") {
        let result = match (raw.get(1), raw.get(2)) {
            (Some(input), Some(output)) => convert(input.as_ref(), output.as_ref()),
            _ => Err("--convert needs IN and OUT.png".to_string()),
        };
        if let Err(e) = result {
            eprintln!("error: {e}");
            process::exit(1);
        }
        return;
    }
    // A movie played as the game's movie player does.
    if raw.iter().any(|a| a == "--movie") {
        if let Err(e) = movie::main(&raw) {
            eprintln!("{e}");
            process::exit(1);
        }
        return;
    }
    // The standalone input layer (tsl-input) over scripted key, mouse and pad states, headless.
    if raw.iter().any(|a| a == "--input") {
        if let Err(e) = tsl_render::exo_backend::run_cli(&raw) {
            eprintln!("{e}");
            process::exit(1);
        }
        return;
    }
    // Headless full-game cutscene & dialogue audit across all modules (audit_dialogues.rs).
    if raw.iter().any(|a| a == "--audit-dialogues") {
        let result = audit_dialogues::run(&raw);
        ui_audio::uninstall();
        if let Err(e) = result {
            eprintln!("error: {e}");
            process::exit(1);
        }
        return;
    }
    // Exhaustive headless full-game loading-zone, cutscene, dialogue, and in-combat simulator (audit_world.rs).
    if raw.iter().any(|a| a == "--audit-world") {
        let result = audit_world::run(&raw);
        ui_audio::uninstall();
        if let Err(e) = result {
            eprintln!("error: {e}");
            process::exit(1);
        }
        return;
    }
    // A GUI screen drawn by the game's GUI code standalone.
    if raw.iter().any(|a| a == "--gui") {
        let result = if raw.iter().any(|a| a.eq_ignore_ascii_case("redeemed_controls")) {
            redeemed_playtest::run_controls_gui(&raw)
        } else {
            // Pass `--redeemed-pack FILE` straight into `gui::main` so the Main Menu -> Options ->
            // Mods checkbox controls whether Redeemed Combat is active and forwarded to launched games.
            let mut gui_raw = Vec::with_capacity(raw.len());
            for arg in &raw {
                if arg == "--powered" {
                    // Ignored when launching Main Menu / CharGen so campaign starts clean.
                    continue;
                }
                gui_raw.push(arg.clone());
            }
            gui::main(&gui_raw)
        };
        ui_audio::uninstall();
        if let Err(e) = result {
            eprintln!("{e}");
            process::exit(1);
        }
        return;
    }
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("error: {e}\n");
            }
            eprintln!("{USAGE}");
            process::exit(2);
        }
    };
    let result = run(args);
    ui_audio::uninstall();
    if let Err(e) = result {
        eprintln!("error: {e}");
        process::exit(1);
    }
    // The game over's Main Menu closed the window : the menu process that started this game shows the main menu
    // again when it reads this code (gui.rs, newgame.rs `MAIN_MENU_EXIT`).
    if tsl_render::window::left_to_menu() {
        process::exit(newgame::MAIN_MENU_EXIT);
    }
}

fn run(mut args: Args) -> Result<(), String> {
    if args.dx12 {
        // SAFETY: Called once on the main thread before any worker or wgpu Instance spawns.
        unsafe { std::env::set_var("WGPU_BACKEND", "dx12") };
    }
    if args.xbox_dev {
        println!("platform: Xbox Series X|S Dev Mode preset active (DirectX 12 + Gamepad)");
    }
    // Phase D standalone 3D arcade launch (`--swoop-race` or `--starfighter`) works even without
    // specifying a KOTOR II module, supporting both interactive 60 FPS windows and `--screenshot`!
    if let Some((track, league)) = args.swoop_race {
        let req = tsl_sim::phase_d::ArcadeLaunch::Swoop {
            track,
            league,
            build: tsl_sim::phase_d::SwoopBuild {
                chassis: 2,
                engine: if league == tsl_sim::phase_d::SwoopLeague::Standard { 2 } else { 3 },
                thruster: if league == tsl_sim::phase_d::SwoopLeague::Standard { 2 } else { 3 },
                gyro: if league == tsl_sim::phase_d::SwoopLeague::Standard { 2 } else { 3 },
                vanes: if league == tsl_sim::phase_d::SwoopLeague::Standard { 2 } else { 3 },
                paint: if league == tsl_sim::phase_d::SwoopLeague::Standard { 0 } else { 4 },
            },
            best_cs: 0,
            master_unlocked: true,
            apex_unlocked: true,
        };
        return match &args.screenshot {
            Some(out) => tsl_render::phase_d_arcade::render_standalone_screenshot(req, (args.width, args.height), out),
            None => tsl_render::phase_d_arcade::run_standalone_window(req, (args.width, args.height)),
        };
    }
    if let Some(mode) = &args.board_shot {
        // SAFETY: Called once on the main thread before boarding state constructs.
        unsafe { std::env::set_var("REDEMPTION_BOARDING_SHOT_MODE", mode) };
    }
    if let Some(mode) = &args.quest_shot {
        // SAFETY: Called once on the main thread before quest ending state constructs.
        unsafe { std::env::set_var("REDEMPTION_QUEST_SHOT_MODE", mode) };
    }
    if let Some(mission) = args.space_board {
        tsl_render::space_quests::set_arcade_preselected_party(None);
        tsl_render::space_quests::set_arcade_rpg_context(true, true);
        return match &args.screenshot {
            Some(out) => tsl_render::phase_d_arcade::render_space_boarding_screenshot(mission, (args.width, args.height), out),
            None => tsl_render::phase_d_arcade::run_space_boarding_standalone(mission, (args.width, args.height)),
        };
    }
    if let Some(mission) = args.space_quest {
        tsl_render::space_quests::set_arcade_preselected_party(None);
        tsl_render::space_quests::set_arcade_rpg_context(true, true);
        return match &args.screenshot {
            Some(out) => tsl_render::phase_d_arcade::render_space_quest_ending_screenshot(mission, (args.width, args.height), out),
            None => tsl_render::phase_d_arcade::run_space_quest_ending_standalone(mission, (args.width, args.height)),
        };
    }
    if args.cockpit {
        // SAFETY: Called once on the main thread before starfighter state constructs.
        unsafe { std::env::set_var("REDEMPTION_START_COCKPIT", "1") };
    }
    if args.starfighter_gauntlet {
        tsl_render::space_quests::set_arcade_rpg_context(true, true);
        use tsl_sim::phase_d::StarfighterMission as M;
        let gauntlet = vec![
            M::TelosExchangeAmbush,
            M::RepublicConvoyEscort,
            M::OnderonBlockade,
            M::DxunMandalorianRaid,
            M::NarShaddaaConvoy,
            M::NalHuttaYachtHeist,
            M::ExchangeShadowFleet,
            M::PeragusDebris,
            M::UnknownRegionsVanguard,
        ];
        return tsl_render::phase_d_arcade::run_standalone_space_gauntlet(gauntlet, (args.width, args.height));
    }
    if let Some(mission) = args.starfighter {
        tsl_render::space_quests::set_arcade_rpg_context(true, true);
        let req = tsl_sim::phase_d::ArcadeLaunch::Starfighter {
            mission,
            loadout: tsl_sim::phase_d::SpaceLoadout::default(),
            campaign_segment: None,
        };
        return match &args.screenshot {
            Some(out) => tsl_render::phase_d_arcade::render_standalone_screenshot(req, (args.width, args.height), out),
            None => tsl_render::phase_d_arcade::run_standalone_window(req, (args.width, args.height)),
        };
    }

    let game = args.game.clone().ok_or("compatible game data not found in Steam or GOG libraries; use --game DIR or set REDEMPTION_GAME_DIR")?;
    // Persist user options (e.g. Wait on Load Screen) to a writable user INI in interactive mode
    // without touching headless tests, drives, or the read-only game install directory.
    let is_interactive_play = args.play
        && args.screenshot.is_none()
        && args.record_dir.is_none()
        && args.drive.is_empty()
        && !args.save_now
        && args.bench.is_none();
    // Optional read-in-place Star Wars Galaxies (.tre / IFF / DDS) mount when `--swg-dir` is given
    // or auto-discovered in interactive play (strictly read-only; zero proprietary bytes bundled).
    if args.swg_dir.is_some() || is_interactive_play {
        if let Some(swg_root) = tsl_formats::swg_tre::SwgMount::discover(args.swg_dir.as_deref()) {
            match tsl_formats::swg_tre::SwgMount::open(&swg_root) {
                Ok(m) => {
                    let s = &m.summary;
                    println!(
                        "swg mount: {} ({} .tre archives, {} files: {} species, {} swoops, {} ships, {} DDS)",
                        s.root.display(),
                        s.mounted_archives,
                        s.total_files,
                        s.alien_species_assets,
                        s.swoop_assets,
                        s.starfighter_assets,
                        s.textures_dds
                    );
                }
                Err(e) => eprintln!("swg mount: skipped {} ({e})", swg_root.display()),
            }
        }
    }
    if args.ini.is_none() && args.screenshot.is_none() && args.drive.is_empty() && !args.save_now && args.bench.is_none() {
        args.ini = Some(default_user_ini_path(&game));
    }
    // In interactive gameplay, auto-discover an installed Redeemed Combat pack so the player can
    // start in their saved mode (`[Mods] RedeemedCombat`) and toggle ON/OFF live mid-session from
    // In-Game Options -> Mods or F7 without restarting. Headless runs stay strict unless explicit.
    let explicit_redeemed = !args.no_redeemed && args.redeemed_pack.is_some();
    if args.no_redeemed {
        args.redeemed_pack = None;
    } else if !explicit_redeemed
        && (is_interactive_play || args.arena)
        && let Some(found) = client_options::discover_redeemed_pack(None)
    {
        mount_redeemed_pack_overlay(&found);
        args.redeemed_pack = Some(found);
    }
    let start_redeemed_active = !args.no_redeemed
        && args.redeemed_pack.is_some()
        && (explicit_redeemed
            || args.arena
            || client_options::load_redeemed_combat_pref(args.ini.as_deref()).unwrap_or(false));
    playsim::set_classic_vanilla_only(args.no_redeemed);
    playsim::set_initial_redeemed_live(start_redeemed_active);
    let save = args.save.as_ref().map(tsl_formats::save::Save::open).transpose().map_err(|e| e.to_string())?;
    let bic = args.bic.as_ref().map(|p| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))).transpose()?;
    let module = match &save {
        Some(save) => Some(save.info.as_ref().ok_or("the save has no savenfo.res")?.last_module.to_ascii_lowercase()),
        None => args.module.clone(),
    };
    // --client (else TSL_CLIENT): which client draws the game (playsim.rs `ClientMode`). The render client needs a
    // server to take its messages from, --play with --scripts or --talk; the other modes keep the area's templates.
    let asked = match args.client {
        Some(m) => Some(m),
        None => match std::env::var("TSL_CLIENT") {
            Ok(v) if !v.trim().is_empty() => Some(playsim::ClientMode::parse(&v).ok_or_else(|| format!("TSL_CLIENT wants match or messages, got {v}"))?),
            _ => None,
        },
    };
    let with_server = args.play && (args.scripts || args.talk.is_some()) && module.is_some();
    let mode = match asked {
        Some(playsim::ClientMode::Messages) if !with_server => {
            println!("ui: client: --client messages needs --play with --scripts (or --talk): no server here to take messages from, so the area's templates are drawn (match)");
            playsim::ClientMode::Match
        }
        Some(m) => m,
        None => {
            if with_server && args.redeemed_pack.is_none() {
                playsim::ClientMode::Messages
            } else {
                playsim::ClientMode::Match
            }
        }
    };
    playsim::set_client_mode(mode);
    // --seed: the server's dice seed, written once by PlaySim as it is built (playsim.rs `set_play_seed`).
    if let Some(seed) = args.seed {
        if with_server {
            playsim::set_play_seed(seed);
            println!("ui: play seed {seed}");
        } else {
            println!("ui: play seed {seed} dropped: --seed needs --play with --scripts (or --talk), no server here to seed");
        }
    }
    if mode == playsim::ClientMode::Messages {
        println!("ui: client: {}", mode.name());
    }
    if args.scripts {
        for line in tsl_sim::load::script_log(&game, args.save.as_deref(), module.as_deref(), 10_000)? {
            println!("{line}");
        }
    }
    // --talk: a conversation in the terminal or the game's window, no scene (talk.rs); with
    // --play, the conversation starts in the scene (play_ui.rs).
    if let Some(tag) = &args.talk
        && !args.play
    {
        return talk::run(talk::Options { game, save: args.save.clone(), module, tag: tag.clone(), window: args.window, sound: args.sound, width: args.width, height: args.height });
    }
    let redeemed_pack = args
        .redeemed_pack
        .as_deref()
        .map(redeemed_playtest::LoadedRedeemedPack::load)
        .transpose()?;
    let t_run_start = std::time::Instant::now();
    // For headless `--screenshot` / `--bench` runs that build their own `Gpu`, overlap D3D12
    // device setup and core shader pipeline compilation on a background thread concurrently with
    // `Resources::new` + `Area::load` + `Scene::build`!
    let bg_gpu_eligible = (args.screenshot.is_some() || args.bench.is_some())
        && args.record_dir.is_none()
        && !(args.play && (args.scripts || args.talk.is_some()) && redeemed_pack.is_none());
    let mut bg_gpu_handle: Option<std::thread::JoinHandle<Result<Gpu, String>>> = if bg_gpu_eligible {
        let samples = args.samples;
        let prewarm_glow = args.glow.unwrap_or_else(|| {
            tsl_render::glow::frame_buffer_enabled(std::fs::read_to_string(game.join("swkotor2.ini")).ok().as_deref())
        });
        let prewarm_pbr = redeemed_pack.is_some()
            || (!tsl_render::planetary_lighting::vanilla_lighting_override_disabled()
                && module.as_deref().is_some_and(|m| {
                    !tsl_render::texture_upgrade::is_r4_excluded_module(m) && !m.eq_ignore_ascii_case("154har")
                })
                && tsl_render::discover_pack_dir().is_some_and(|p| p.join("env_models.toml").is_file()));
        Some(std::thread::spawn(move || {
            let instance = tsl_render::gpu::preferred_wgpu_instance();
            pollster::block_on(Gpu::new_with_startup_prewarm(&instance, None, samples, prewarm_glow, prewarm_pbr))
        }))
    } else {
        None
    };
    let mut res = Resources::new(&game, module.as_deref(), &args.texture_pack).map_err(|e| e.to_string())?;
    let t_after_res = std::time::Instant::now();
    if let Some(pack) = &redeemed_pack {
        pack.mount_into(&mut res);
    }
    let (scene, default_camera, title, fov, play, traveller) = match &module {
        Some(module) => {
            if let Some(save) = &save {
                res.mount_save(save);
            }
            let has_saved_module = save.as_ref().is_some_and(|s| s.current_module().ok().flatten().is_some());
            let mut area = Area::load(&mut res, module, args.objects && !has_saved_module).map_err(|e| e.to_string())?;
            let mut player = match &save {
                Some(save) if args.objects => load_save_objects(&mut res, &mut area, save)?,
                _ => None,
            };
            let is_arena_sandbox = is_arena_sandbox_module(Some(module.as_str()));
            // --play walks the saved player, or a stand-in at the entry point.
            let mut spawn = match (args.play, &player, area.entry) {
                (false, _, _) => None,
                (true, Some(player), _) => Some(player.clone()),
                (true, None, _) if let Some(bic) = &bic => Some(newgame::spawn(&mut res, &mut area, bic)?),
                (true, None, Some(entry)) if start_redeemed_active && !is_arena_sandbox => {
                    Some(stand_in_campaign_exile(&mut res, &mut area, entry))
                }
                (true, None, Some(entry)) => Some(stand_in(&mut res, &mut area, entry, start_redeemed_active)),
                (true, None, None) => return Err("--play: the module has no entry point (module.ifo) and there is no save".into()),
            };
            // --client messages: what a 5/1 carries is the render client's to draw (the player's creature and its
            // party with it); the walking world keeps every object.
            if playsim::messages() {
                println!("{}", area.leave_out_sent().line(module));
                for s in spawn.iter_mut().chain(player.iter_mut()) {
                    s.object = None;
                }
            }
            let mut scene = Scene::build(&mut res, &area, args.time);
            scene.gob_flags.nv2x = args.gpu_class.nv2x_level_shaders();
            if let Some(t) = args.room_time {
                scene.set_room_clock(t);
            }
            // --state: the game's creatures, animations and room clocks at a capture.
            if let Some(path) = &args.state {
                let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
                match tsl_render::scene_state::State::parse(&text)? {
                    Some(state) => {
                        let report = tsl_render::scene_state::apply(&mut scene, &state, &|id| tsl_render::scene_state::area_tag(&area, id));
                        for line in &report.lines {
                            println!("state: {line}");
                        }
                    }
                    None => println!("state: {} has no scene state (a sidecar from before it); nothing set", path.display()),
                }
                // The player's shadow switch (internal field), when the sidecar has the game's lights.
                if let Some(on) = tsl_render::shadows::sidecar_player_shadow_on(&text) {
                    scene.player_shadow_on = on;
                    println!("state: the player's shadow switch is {}", if on { "on" } else { "off" });
                }
                if let Some(strength) = tsl_render::shadows::sidecar_shadow_strength(&text) {
                    scene.shadow_strength = strength;
                    println!("state: the shadow's strength is {strength}");
                }
            }
            // Who a transition takes along.
            let traveller = spawn.clone();
            let play = match spawn {
                Some(spawn) => {
                    let mut play = play(&mut res, &mut area, &mut scene, spawn, ini_camera(&game))?;
                    // The subareas the player starts in (no events: a load, not an arrival).
                    let pos = play.player.pos;
                    if let World::Sim(sim) = &mut play.world {
                        play.travel.arrive(sim, pos, false, 0.0);
                    }
                    Some(play)
                }
                None => None,
            };
            // The player's creature is the one whose shadow light casts the shadows.
            // By its tsl-world id: --state has moved and turned it (set_transform rewrites
            // `placed`), so the whole Placed no longer equals the area's (Scene::instance_of).
            let player_instance = player.as_ref().and_then(|p| p.object).and_then(|o| area.objects.get(o)).and_then(|placed| scene.instance_of(placed));
            scene.shadow_focus = match &play {
                Some(play) => play.instance,
                None => player_instance,
            };
            // --vfx: the visual effects on their objects (src/vfx.rs), the player's (or the first
            // creature's) without a tag.
            if !args.vfx.is_empty() {
                let appearance_of = |id: u32| match area.sim.as_ref().and_then(|s| s.get(tsl_world::ObjectId(id))) {
                    Some(tsl_sim::Thing::Creature(c)) => Some(c.data.stats.appearance_type as u32),
                    _ => None,
                };
                let mut tagged: Vec<(String, usize, Option<u32>)> = Vec::new();
                for (i, inst) in scene.instances.iter().enumerate() {
                    let Some(id) = inst.placed.object.filter(|_| inst.attach.is_none()) else { continue };
                    if let Some(tag) = tsl_render::scene_state::area_tag(&area, id.0) {
                        tagged.push((tag, i, appearance_of(id.0)));
                    }
                }
                let find = |tag: &str| tagged.iter().find(|t| t.0.eq_ignore_ascii_case(tag)).map(|t| (t.1, t.2));
                let first_creature = scene.instances.iter().position(|i| i.attach.is_none() && i.placed.kind == tsl_render::area::ObjectKind::Creature);
                let default = scene.shadow_focus.or(first_creature).map(|i| (i, scene.instances[i].placed.object.and_then(|o| appearance_of(o.0))));
                for text in &args.vfx {
                    let spec = tsl_render::vfx::Spec::parse(text)?;
                    let done = scene.apply_vfx_spec(&spec, &find, default).map_err(|e| format!("{e} (tags here: {})", tagged.iter().map(|t| t.0.as_str()).collect::<Vec<_>>().join(" ")))?;
                    println!("{done}");
                }
            }
            let camera = match (player, area.entry) {
                // Behind the player as the game's follow camera stands (follow.rs): the
                // area's camera style, facing the player's way, settled against the rooms'
                // walls and the closed doors.
                (Some(p), _) => {
                    let style = CameraStyle::from_table(res.table("camerastyle").as_deref(), area.lighting.camera_style.max(0) as usize);
                    let (position, d) = p.spot;
                    let facing = if d == [0.0, 0.0] { 0.0 } else { d[1].atan2(d[0]) };
                    let eye = tsl_render::follow::eye_height(&scene, player_instance, res.table("appearance").as_deref(), p.appearance);
                    let mut follow = FollowCamera::new(style, ini_camera(&game), Vec3::from(position), facing, eye);
                    if let Some(sim) = &area.sim {
                        let appearance = res.table("appearance");
                        let rays = AreaRays { walkmesh: Some(&sim.walkmesh), sim: Some(sim), scene: Some(&scene), appearance: appearance.as_deref() };
                        follow.frame(Vec3::from(position), Vec3::Z, &FollowInput::default(), 0.0, &rays);
                    }
                    follow.camera(style.view_angle)
                }
                (None, Some((p, d))) => {
                    let yaw = if d == [0.0, 0.0] { 0.0 } else { d[1].atan2(d[0]).to_degrees() };
                    Camera::new(Vec3::new(p[0], p[1], p[2] + 1.8), yaw, 0.0)
                }
                (None, None) => Camera::new(Vec3::new(0.0, 0.0, 2.0), 0.0, 0.0),
            };
            let fov = camera_fov(&mut res, area.lighting.camera_style);
            // --state: the Gobs' light records' fades as the game held them (src/lights_check.rs).
            if let Some(path) = &args.state
                && let Ok(Some(game)) = std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|t| tsl_render::lights_check::parse(&t))
            {
                let fades = tsl_render::lights_check::recorded_fades(&scene, &game);
                let below = fades.iter().filter(|(_, f)| f.iter().any(|&(_, x)| x < 1.0)).count();
                println!("state: the light records of {} Gobs, {below} with a light still fading in", fades.len());
                scene.light_fades = fades.into_iter().collect();
            }
            // TSL_PARTICLES=0 (a debug switch): no emitters, to tell what the particles add to a capture.
            if std::env::var("TSL_PARTICLES").is_ok_and(|v| v == "0") {
                scene.emitters.clear();
                println!("state: particles hidden (TSL_PARTICLES=0)");
            }
            if args.info {
                print_info(&area, &scene, &res);
            } else if std::env::var("TSL_LIGHTS").is_ok_and(|v| v == "1") {
                // tsl-diff's capture sets this to show the player's lights next to the game's.
                for line in scene.light_lines() {
                    println!("{line}");
                }
                // The game's recorded sets against redemption (src/lights_check.rs).
                if let Some(path) = &args.state
                    && let Ok(Some(game)) = std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|t| tsl_render::lights_check::parse(&t))
                {
                    for line in tsl_render::lights_check::check(&scene, &game).0 {
                        println!("lights: {line}");
                    }
                }
            }
            for w in &area.warnings {
                eprintln!("warning: {w}");
            }
            let camera = match &play {
                Some(play) => play.camera(&camera),
                None => camera,
            };
            (scene, camera, format!("Project Redemption — {module} ({})", area.name), fov, play, traveller)
        }
        None => {
            let name = args.model.clone().unwrap_or_default();
            let (scene, camera) = model_scene(&mut res, &name, args.anim.as_deref(), args.time)?;
            if args.info {
                println!("{} meshes", scene.items.len());
            }
            (scene, camera, format!("Project Redemption — {name}"), tsl_render::camera::DEFAULT_FOV, None, None)
        }
    };
    let (mut scene, mut default_camera, mut title, mut fov, mut play) = (scene, default_camera, title, fov, play);
    // The module the viewer ends up in (--travel moves it), for --sound.
    let mut current_module = module.clone();
    let mut current_tag = Vec::new();
    // With --scripts (or --talk) the server decides the transition: --travel waits for the UI's
    // simulation (below).
    let server_travel = args.scripts || args.talk.is_some();
    if let (Some(tag), Some(p), Some(traveller), false) = (&args.travel, play.as_mut(), &traveller, server_travel) {
        let destination = step_into(p, tag)?;
        current_module = Some(destination.module.clone());
        current_tag = destination.tag.clone();
        let arrival = travel_to_with_redeemed(&game, &args.texture_pack, &destination, p, traveller, redeemed_pack.as_ref())?;
        default_camera = arrival.play.camera(&default_camera);
        (scene, title, fov, play) = (arrival.scene, arrival.title, arrival.fov, Some(arrival.play));
    }
    if args.powered {
        scene.set_weapons_powered(true);
    }
    let mut redeemed_pt = match (&redeemed_pack, play.as_mut()) {
        (Some(pack), Some(p)) => {
            let pc = traveller.as_ref().and_then(|t| t.creature.as_ref());
            let mut pt = redeemed_playtest::RedeemedPlaytest::new(pack.clone(), &mut res, &mut scene, p, args.powered, pc)?;
            default_camera = p.camera(&default_camera);
            fov = p.follow.style.view_angle;
            if start_redeemed_active {
                pt.print_banner();
            } else {
                pt.enter_classic(false, &mut scene, Some(p));
                println!("redeemed: pack loaded in Classic mode (toggle ON live in Options -> Mods or press F7)");
            }
            Some(pt)
        }
        _ => None,
    };
    // The weather: the save's state (not after --travel), before any frame runs.
    let git = if args.travel.is_none() { save.as_ref().and_then(sound::saved_git) } else { None };
    prepare_weather(&mut scene, &args, git.as_deref());
    // --yaw: the follow camera turned to look that way, settled against the walls there.
    if let (Some(p), Some(yaw)) = (play.as_mut(), args.yaw) {
        p.follow.yaw = yaw - 90.0;
        p.follow.position = Vec3::ZERO;
        for _ in 0..8 {
            p.follow.frame(p.player.pos, Vec3::Z, &FollowInput::default(), 0.0, &p.world.rays_in(&scene, p.motion.appearance.as_deref()));
        }
        default_camera = p.camera(&default_camera);
    }
    let mut options = Options {
        width: args.width,
        height: args.height,
        samples: args.samples,
        fog: args.fog,
        gamma: args.gamma.unwrap_or_else(|| ini_gamma(&game)),
        // sets the clear colour to the fog colour whenever it sets the fog.
        clear: scene.lighting.fog_colour,
        glow: args.glow.unwrap_or_else(|| tsl_render::glow::frame_buffer_enabled(std::fs::read_to_string(game.join("swkotor2.ini")).ok().as_deref())),
        soft_shadows: args.soft_shadows.unwrap_or_else(|| {
            tsl_render::render_options::RenderOptions::from_ini(std::fs::read_to_string(game.join("swkotor2.ini")).ok().as_deref()).soft_shadows_drawn()
        }),
    };
    if options.soft_shadows {
        println!("soft shadows: on (Scene::virtual method's ATI path: soft_shadows_gpu.rs)");
    }
    // Enable sound call collection and open the area sound / ui_audio BEFORE PlayUi runs initial
    // OnModuleLoad / OnEnter scripts and load_hold so opening dialogues, holo logs, and sound
    // objects are never started silent against an uninitialized audio backend (R2-03, R2-22).
    if args.sound {
        tsl_render::sound_calls::enable();
    }
    // Open live area/UI audio for every interactive window run with `--sound` (even when `--drive`
    // opens a screen such as the Galaxy Map on startup), plus headless `TSL_AUDIO_NULL=1` audits;
    // skip only non-null headless `--screenshot` / `--record-dir`.
    let audio_headless_null = std::env::var_os("TSL_AUDIO_NULL").is_some();
    let sound = match (
        &current_module,
        args.sound && ((args.screenshot.is_none() && args.record_dir.is_none()) || audio_headless_null),
    ) {
        (Some(module), true) => {
            let git = if args.travel.is_none() { save.as_ref().and_then(sound::saved_git) } else { None };
            let appearance = traveller.as_ref().and_then(|t| t.appearance);
            match sound::Sound::open(&game, module, git.as_deref(), appearance, args.info) {
                Ok(s) => Some(std::rc::Rc::new(std::cell::RefCell::new(s))),
                Err(e) => {
                    eprintln!("warning: --sound: {e}; staying silent");
                    None
                }
            }
        }
        _ => None,
    };
    // --play --scripts (or --talk): the HUD and the conversation window over the scene, with
    // tsl-sim running the game (play_ui.rs).
    let mut ui = match (play.as_ref(), &module) {
        (Some(p), Some(m)) if (args.scripts || args.talk.is_some()) && bic.is_some() => {
            let sim = playsim::PlaySim::new_game(&game, m, bic.as_deref().unwrap_or_default(), &scene, p.instance)?;
            Some(play_ui::PlayUi::with_sim(&game, sim, m, p, args.talk.clone(), (args.width, args.height), fov)?)
        }
        (Some(p), Some(m)) if args.scripts || args.talk.is_some() => Some(play_ui::PlayUi::new(&game, args.save.as_deref(), m, &scene, p, args.talk.clone(), (args.width, args.height), fov)?),
        _ => None,
    };
    let is_arena_sandbox = is_arena_sandbox_module(module.as_deref());
    if let (Some(u), Some(p)) = (ui.as_mut(), play.as_mut())
        && start_redeemed_active
    {
        if args.save.is_none() && bic.is_none() {
            if is_arena_sandbox {
                u.bootstrap_redeemed_party(&mut scene, p);
            } else {
                u.bootstrap_campaign_exile(&mut scene, p);
            }
        } else if !is_arena_sandbox && u.sim.client.is_none() && u.sim.pc != tsl_nwscript::commands::INVALID {
            // Campaign launch via `--save` or `--bic` (New Game / CharGen): rebuild the player body
            // from the authoritative simulation PC so no startup playtest lightsaber remains attached
            // to an unarmed / vibroblade / plasma-torch character.
            u.sim.player_redraw = true;
            for line in u.sim.follow_control(&mut scene, Some(p)) {
                println!("{line}");
            }
        }
    }
    if let (Some(ui), Some(p), Some(m)) = (ui.as_mut(), play.as_ref(), &current_module)
        && Some(m) != module.as_ref()
    {
        ui.set_fov(fov);
        ui.travelled_at(m, &current_tag, &scene, p);
    }
    // --travel with the server running: the player put in the transition, the server's handlers
    // move the game (play_ui.rs `travel_by_server`), the destination loaded and the simulation
    // entering it.
    if let (Some(tag), Some(u), Some(traveller)) = (&args.travel, ui.as_mut(), &traveller)
        && let Some(p) = play.as_mut()
    {
        let at = transition_spot(p, u.sim.runner.server.area.as_ref(), tag)?;
        let destination = play_ui::travel_by_server(u, &mut scene, p, at, tag)?;
        current_module = Some(destination.module.clone());
        let arrival = play_ui::with_loading_screen(u, &destination.module, || travel_to_with_redeemed(&game, &args.texture_pack, &destination, p, traveller, redeemed_pack.as_ref()))?;
        default_camera = arrival.play.camera(&default_camera);
        (scene, title, fov, play) = (arrival.scene, arrival.title, arrival.fov, Some(arrival.play));
        if let Some(p) = play.as_mut() {
            u.set_fov(fov);
            u.travelled_at(&destination.module, &destination.tag, &scene, p);
            if let Some(pt) = redeemed_pt.as_mut() {
                use tsl_render::window::PlaytestHook as _;
                pt.on_module_loaded(&mut scene, p);
            }
        }
        if let Some(s) = &sound {
            s.borrow_mut().enter(&destination.module);
        }
        u.loading(tsl_render::overlay::Loading::Hide);
    }
    // --client messages: the load is held before anything is drawn (playsim.rs `load_hold`; a frame would hold it
    // too, but a --screenshot without --drive runs none).
    if let (Some(u), Some(p)) = (ui.as_mut(), play.as_mut()) {
        u.sim.load_hold(&mut scene, Some(p));
    }
    // Sync the initial authoritative `tsl-sim` PC, party, weapon, and hostile snapshot into
    // `RedeemedPlaytest` right after party bootstrap / save / bic / load_hold initialization.
    if let (Some(pt), Some(u)) = (redeemed_pt.as_mut(), ui.as_ref()) {
        use tsl_render::window::PlaytestHook as _;
        if let Some(snap) = u.redeemed_sim_snapshot(&scene) {
            pt.sync_sim_snapshot(&snap);
        }
    }
    // --sound with a headless --drive: the conversation's sound is open before the first frame
    // (a window opens it with the area's mixer, sound.rs); TSL_AUDIO_NULL=1 for no device.
    if args.sound
        && sound.is_none()
        && ui.is_some()
        && !args.drive.is_empty()
        && let Err(e) = ui_audio::install(&game, None)
    {
        eprintln!("warning: --sound: {e}; staying silent");
    }
    // The save and load screen's saves folder.
    if let Some(u) = ui.as_mut() {
        u.set_saves(&args.saves.clone().unwrap_or_else(default_user_saves_dir));
        u.set_ini(&game, args.ini.as_deref());
        u.set_redeemed_combat_active(start_redeemed_active, redeemed_pack.is_some());
    }
    // The headless screenshots' GPU (one instance for the drive's and the final one).
    let mut shots = play_ui::Shots::new(args.samples);
    // The save and load screen's session (loadgame.rs): the running game's save, module and player.
    // A game never saved (--bic, a module from its templates) has one too: its first save is
    // written from the simulation alone.
    let session: Option<std::rc::Rc<std::cell::RefCell<loadgame::Session>>> = match (&args.save, &traveller, ui.is_some()) {
        (source, Some(tr), true) => Some(std::rc::Rc::new(std::cell::RefCell::new(loadgame::Session {
            game: game.clone(),
            pack: args.texture_pack.clone(),
            size: (args.width, args.height),
            saves: args.saves.clone().unwrap_or_else(default_user_saves_dir),
            ini: args.ini.clone(),
            source: source.clone(),
            module: current_module.clone().unwrap_or_default(),
            traveller: tr.clone(),
        }))),
        _ => None,
    };
    // Co-op (coop.rs): the host's listener or the guest's play connection, once the game is up.
    struct CoopGuard;
    impl Drop for CoopGuard {
        fn drop(&mut self) {
            coop::shutdown();
        }
    }
    let coop_launch = match (args.coop_host, &args.coop_join) {
        (Some(port), _) => {
            let mut cfg = coop::Prefs::load().host_config();
            cfg.port = port;
            if let Some(lobby) = &args.coop_lobby {
                cfg.lobby_name = lobby.clone();
            }
            if let Some(pw) = &args.coop_password {
                cfg.password = pw.clone();
            }
            if args.coop_no_hotjoin {
                cfg.hotjoin = false;
            }
            if args.coop_lan_only {
                cfg.public_lobby = false;
            }
            if args.coop_no_upnp {
                cfg.upnp = false;
            }
            if let Some(dir) = &args.coop_directory {
                cfg.directory_url = dir.clone();
            }
            if let Some(max) = args.coop_max_players {
                cfg.max_players = max;
            }
            Some(coop::Launch::Host(cfg))
        }
        (None, Some(address)) => {
            let bic = match &args.coop_bic {
                Some(p) if p.as_os_str().eq_ignore_ascii_case("none") => None,
                Some(p) => Some(p.clone()),
                None => {
                    let default_bic = coop::guest_bic_path();
                    default_bic.is_file().then_some(default_bic)
                }
            };
            Some(coop::Launch::Guest {
                address: address.clone(),
                bic,
                password: args.coop_password.clone().unwrap_or_default(),
            })
        }
        _ => None,
    };
    let _coop_guard = if let Some(launch) = &coop_launch {
        if ui.is_none() {
            return Err("co-op needs a game in play (--play --scripts with a save or a module)".into());
        }
        let name = args.coop_name.clone().unwrap_or_else(coop::default_name);
        coop::start(launch, &name, &game)?;
        Some(CoopGuard)
    } else {
        None
    };
    if let Some(ui) = ui.as_mut().filter(|_| !args.drive.is_empty() && redeemed_pt.is_none()) {
        let (game, pack) = (game.clone(), args.texture_pack.clone());
        let traveller = traveller.clone().ok_or("--drive: no traveller")?;
        let mut spot = |p: &Play, server: Option<&tsl_render::area::SimArea>, tag: &str| transition_spot(p, server, tag);
        let rp = redeemed_pack.clone();
        let mut load = |d: &Destination, from: &Play| travel_to_with_redeemed(&game, &pack, d, from, &traveller, rp.as_ref());
        let driven = play_ui::Driven { play: &mut play, scene: &mut scene, fov: &mut fov, title: &mut title, module: &mut current_module, options: &mut options, session: session.as_ref() };
        let driven_result = play_ui::drive(ui, &args.drive, driven, &mut shots, &mut spot, &mut load);
        gap_log::report(&ui.sim);
        driven_result?;
        if let Some(p) = play.as_ref() {
            default_camera = p.camera(&default_camera);
        }
        if let Some(s) = &session
            && let Some(m) = &current_module
        {
            s.borrow_mut().module = m.clone();
        }
    } else if let Some(p) = play.as_mut().filter(|_| !args.drive.is_empty()) {
        // Warm weather unconditionally before `--drive` (even without `--record-dir`) so
        // `Weather::frame` and `261tel` `polar_snow::step_polar_plateau` tick during driven frames!
        {
            let mut init_cam = args.camera.clone().unwrap_or_else(|| p.camera(&default_camera));
            init_cam.fov = args.fov.unwrap_or(fov);
            init_cam.near = args.near.unwrap_or(init_cam.near);
            init_cam.far = args.far.unwrap_or(init_cam.far);
            start_weather(&mut scene, &args, &init_cam);
        }
        // Optional headless 30fps frame-by-frame recorder (`--record-dir DIR [--record-stride N]`).
        let mut recorder: Option<(PathBuf, Gpu, u32, u32)> = if let Some(dir) = &args.record_dir {
            std::fs::create_dir_all(dir).map_err(|e| format!("--record-dir {}: {e}", dir.display()))?;
            let instance = tsl_render::gpu::preferred_wgpu_instance();
            let mut gpu = pollster::block_on(Gpu::new(&instance, None, args.samples))?;
            options.glow = gpu.initialize_frame_buffer_modifications(options.glow);
            options.clear = scene.lighting.fog_colour;
            let pack_models = redeemed_pack.as_ref().map(|p| p.manifest.resolved_model_overrides());
            tsl_render::env_overhaul::apply_env_models_for_scene(&mut gpu, &scene, pack_models.as_ref());
            gpu.load_scene(&scene);
            Some((dir.clone(), gpu, 0u32, 0u32))
        } else {
            None
        };
        let stride = args.record_stride.max(1);
        let mut drive_cam: Option<Camera> = args.camera.clone();
        let capture_step = |rec: &mut Option<(PathBuf, Gpu, u32, u32)>,
                            scene: &Scene,
                            p: &Play,
                            pt: Option<&mut redeemed_playtest::RedeemedPlaytest>,
                            options: &Options,
                            override_cam: Option<&Camera>|
         -> Result<(), String> {
            let Some((dir, gpu, step_idx, frame_idx)) = rec.as_mut() else {
                return Ok(());
            };
            let take = *step_idx % stride == 0;
            *step_idx += 1;
            if !take {
                return Ok(());
            }
            let mut cam = override_cam.cloned().unwrap_or_else(|| p.camera(&default_camera));
            cam.fov = args.fov.unwrap_or(fov);
            cam.near = args.near.unwrap_or(cam.near);
            cam.far = args.far.unwrap_or(cam.far);
            let out_path = dir.join(format!("frame_{:04}.png", *frame_idx));
            let mut opts = options.clone();
            opts.clear = scene.lighting.fog_colour;
            let mut pt = pt;
            let mut pass = |device: &wgpu::Device, queue: &wgpu::Queue, view: &wgpu::TextureView, size: (u32, u32)| {
                if let Some(r) = pt.as_deref_mut() {
                    r.draw_headless(device, queue, view, tsl_render::gpu::COLOUR_FORMAT, size, opts.gamma, &cam);
                }
            };
            gpu.screenshot_overlaid(scene, &cam, &opts, &out_path, &mut pass)?;
            *frame_idx += 1;
            Ok(())
        };

        // --drive: the keys held for a while, frame by frame, as the window would.
        for (keys, secs) in &args.drive {
            if let Some(spec) = keys.strip_prefix("pos=") {
                let v: Vec<f32> = spec.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                if v.len() >= 3 {
                    let pos = glam::Vec3::new(v[0], v[1], v[2]);
                    p.player.pos = pos;
                    if let Some(&yaw_deg) = v.get(3) {
                        p.player.facing = yaw_deg.to_radians();
                        p.follow.yaw = yaw_deg - 90.0;
                        p.follow.look_yaw = yaw_deg - 90.0;
                    }
                    if let Some(inst) = p.instance {
                        scene.set_transform(inst, pos, p.player.facing - std::f32::consts::FRAC_PI_2);
                    }
                    if let Some(u) = ui.as_mut() {
                        u.sim.jump_player(pos);
                        let mut comp_moves: Vec<(u32, glam::Vec3)> = Vec::new();
                        if let Some(area) = u.sim.runner.server.area.as_mut() {
                            let fwd = glam::Vec3::new(p.player.facing.cos(), p.player.facing.sin(), 0.0);
                            let right = glam::Vec3::new(p.player.facing.sin(), -p.player.facing.cos(), 0.0);
                            let mut comp_idx = 0usize;
                            for &cid in &u.sim.runner.server.party.creatures {
                                if cid != u.sim.pc {
                                    let side = if comp_idx % 2 == 0 { -1.35 } else { 1.35 };
                                    let back = 1.45 + (comp_idx / 2) as f32 * 1.1;
                                    let off = pos - fwd * back + right * side;
                                    area.set_position(
                                        tsl_world::ObjectId(cid),
                                        off.to_array().map(f32::to_bits),
                                        true,
                                    );
                                    comp_moves.push((cid, off));
                                    comp_idx += 1;
                                }
                            }
                        }
                        for (cid, off) in comp_moves {
                            if let Some(cinst) = u.sim.instance_of(cid) {
                                scene.set_transform(cinst, off, p.player.facing - std::f32::consts::FRAC_PI_2);
                            }
                        }
                    }
                }
                continue;
            }
            if let Some(spec) = keys.strip_prefix("cam=") {
                let v: Vec<f32> = spec.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                if v.len() == 6 {
                    drive_cam = Some(Camera::looking_at(
                        glam::Vec3::new(v[0], v[1], v[2]),
                        glam::Vec3::new(v[3], v[4], v[5]),
                    ));
                }
                continue;
            }
            if let Some(spec) = keys.strip_prefix("global=")
                && let Some((name, val_s)) = spec.split_once('=')
                && let Ok(val) = val_s.trim().parse::<u8>()
                && let Some(u) = ui.as_mut()
            {
                let key = name.trim().as_bytes();
                if tsl_nwscript::commands::globals::find(&u.sim.runner.server.globals, key).is_none() {
                    let _ = tsl_nwscript::commands::globals::add(
                        &mut u.sim.runner.server.globals,
                        key,
                        tsl_nwscript::commands::globals::KIND_NUMBER,
                    );
                }
                tsl_nwscript::commands::globals::set_value_number(&mut u.sim.runner.server.globals, key, val);
                continue;
            }
            if let Some(tag_q) = keys.strip_prefix("hostile=")
                && let Some(u) = ui.as_mut()
            {
                let q = tag_q.trim().to_ascii_lowercase();
                let ids: Vec<u32> = u
                    .sim
                    .runner
                    .server
                    .area
                    .as_ref()
                    .map(|area| {
                        area.list
                            .iter()
                            .copied()
                            .filter(|&oid| {
                                area.creature(oid).is_some_and(|c| {
                                    String::from_utf8_lossy(&c.data.object.tag)
                                        .trim()
                                        .to_ascii_lowercase()
                                        .contains(&q)
                                })
                            })
                            .map(|o| o.0)
                            .collect()
                    })
                    .unwrap_or_default();
                for cid in ids {
                    let _ = u.sim.runner.engine_call(
                        "ChangeToStandardFaction",
                        &[tsl_nwscript::vm::Value::Object(cid), tsl_nwscript::vm::Value::Int(1)],
                        cid,
                    );
                }
                continue;
            }
            if let Some(hp_s) = keys.strip_prefix("hp=")
                && let Ok(hp_val) = hp_s.trim().parse::<i32>()
                && let Some(u) = ui.as_mut()
            {
                let clamped = hp_val.clamp(1, i32::from(i16::MAX));
                if let Some(area) = u.sim.runner.server.area.as_mut() {
                    for &cid in &u.sim.runner.server.party.creatures {
                        if let Some(tsl_sim::area::Thing::Creature(cr)) = area.objects.get_mut(&tsl_world::ObjectId(cid)) {
                            cr.data.object.max_hp = clamped as u32;
                            cr.data.object.current_hp = clamped as u32;
                            cr.data.current_hit_points_read = clamped as i16;
                        }
                    }
                }
                if let Some(pt) = redeemed_pt.as_mut() {
                    pt.set_pc_hp_for_drive(clamped);
                }
                continue;
            }
            if keys == "telos_surface_save"
                && let Some(u) = ui.as_mut()
            {
                u.sim.setup_telos_surface_player_save(&mut scene, p);
                if let Some(pt) = redeemed_pt.as_mut()
                    && let Some(snap) = u.redeemed_sim_snapshot(&scene)
                {
                    use tsl_render::window::PlaytestHook as _;
                    pt.sync_sim_snapshot(&snap);
                }
                continue;
            }
            if let Some(spec) = keys.strip_prefix("save=")
                && let Some(u) = ui.as_mut()
                && let Some(sess) = session.as_ref()
            {
                use tsl_render::overlay::Overlay as _;
                let (slot, name) = spec.split_once('/').unwrap_or(("new", spec));
                u.drive_save(slot, name)?;
                if let Some(tsl_render::overlay::Request::Save(r)) = u.request() {
                    let mut cam = p.camera(&default_camera);
                    cam.fov = args.fov.unwrap_or(fov);
                    let tga = shots.tga(&scene, &cam, &options)?;
                    let line = sess.borrow_mut().save(&r, p, Some(&u.sim.runner.server), tga)?;
                    println!("{line}");
                }
                continue;
            }
            if let Some(gear_spec) = keys.strip_prefix("qa_gear=")
                && let Some(u) = ui.as_mut()
            {
                u.sim.equip_qa_showcase_party(&mut scene, p, gear_spec);
                if let Some(pt) = redeemed_pt.as_mut()
                    && let Some(snap) = u.redeemed_sim_snapshot(&scene)
                {
                    use tsl_render::window::PlaytestHook as _;
                    pt.sync_sim_snapshot(&snap);
                }
                continue;
            }
            if keys == "forcepush_swoop"
                && let Some(u) = ui.as_mut()
            {
                use tsl_render::overlay::Overlay as _;
                let target_pos = u
                    .sim
                    .telos
                    .nearest_mounted_swoop_pos(p.player.pos)
                    .unwrap_or(p.player.pos + glam::Vec3::new(p.player.facing.cos() * 10.0, p.player.facing.sin() * 10.0, 0.5));
                let delta = (target_pos - p.player.pos).truncate();
                let fwd = if delta.length_squared() > 1e-4 {
                    glam::Vec3::new(delta.x, delta.y, 0.0).normalize()
                } else {
                    glam::Vec3::new(p.player.facing.cos(), p.player.facing.sin(), 0.0)
                };
                p.player.facing = fwd.y.atan2(fwd.x);
                if let Some(inst) = p.instance {
                    scene.set_transform(inst, p.player.pos, p.player.facing - std::f32::consts::FRAC_PI_2);
                    let _ = scene.set_animation(inst, &["castout1", "fpush", "fwave", "cpause1"]);
                }
                u.on_redeemed_force_push(
                    tsl_render::window::RedeemedForcePushEvent {
                        origin: p.player.pos,
                        forward: fwd,
                        radius: 42.0,
                        cone_cos: 0.25,
                        force_strength: 1.0,
                    },
                    &mut scene,
                );
                continue;
            }
            if keys == "purge_gas"
                && let Some(u) = ui.as_mut()
            {
                let sec_ids: Vec<u32> = u
                    .sim
                    .runner
                    .server
                    .area
                    .as_ref()
                    .map(|area| {
                        area.list
                            .iter()
                            .copied()
                            .filter(|&oid| {
                                matches!(
                                    area.get(oid),
                                    Some(tsl_sim::area::Thing::Placeable(pl))
                                        if String::from_utf8_lossy(&pl.object.tag).trim().eq_ignore_ascii_case("security")
                                            || String::from_utf8_lossy(&pl.template).trim_end_matches('\0').trim().eq_ignore_ascii_case("pnltel002")
                                )
                            })
                            .map(|o| o.0)
                            .collect()
                    })
                    .unwrap_or_default();
                for sid in sec_ids {
                    let _ = u.sim.runner.engine_call(
                        "SetLocalBoolean",
                        &[
                            tsl_nwscript::vm::Value::Object(sid),
                            tsl_nwscript::vm::Value::Int(30),
                            tsl_nwscript::vm::Value::Int(1),
                        ],
                        sid,
                    );
                }
                continue;
            }
            if keys == "polar_door_open" {
                let idxs: Vec<usize> = scene
                    .instances
                    .iter()
                    .enumerate()
                    .filter(|(_, inst)| {
                        inst.placed.model.eq_ignore_ascii_case("pr_tel_polar_door")
                            || inst.placed.template.eq_ignore_ascii_case("pr_tel_polar_door")
                    })
                    .map(|(i, _)| i)
                    .collect();
                for i in idxs {
                    let _ = scene.set_animation(i, &["open"]);
                }
                continue;
            }
            if let Some(door_q) = keys.strip_prefix("open=")
                && let Some(u) = ui.as_mut()
            {
                let q = door_q.trim().to_ascii_lowercase();
                let dids: Vec<u32> = u
                    .sim
                    .runner
                    .server
                    .area
                    .as_ref()
                    .map(|area| {
                        area.list
                            .iter()
                            .copied()
                            .filter(|&oid| {
                                matches!(area.get(oid), Some(tsl_sim::area::Thing::Door(d)) if String::from_utf8_lossy(&d.object.tag).trim().to_ascii_lowercase().contains(&q))
                            })
                            .map(|o| o.0)
                            .collect()
                    })
                    .unwrap_or_default();
                for did in dids {
                    if let Some(tsl_sim::area::Thing::Door(d)) = u.sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(did))) {
                        d.locked = 0;
                    }
                    let _ = u.sim.runner.engine_call("SetLocked", &[tsl_nwscript::vm::Value::Object(did), tsl_nwscript::vm::Value::Int(0)], did);
                    let _ = u.sim.runner.engine_call("ActionOpenDoor", &[tsl_nwscript::vm::Value::Object(did)], did);
                }
                continue;
            }
            if keys == "grant_force_sight"
                && let Some(u) = ui.as_mut()
            {
                tsl_sim::disturbances::grant_force_sight(&mut u.sim.runner);
                println!("ui: Force Sight acquired (spells.2da row 176 + PR_FORCE_SIGHT=1)");
                continue;
            }
            if let Some(planet) = keys.strip_prefix("galaxy=")
                && let Some(u) = ui.as_mut()
            {
                use tsl_render::overlay::Overlay as _;
                u.drive_galaxy(planet)?;
                let frames = ((secs * 30.0).round() as u32).max(1);
                for _ in 0..frames {
                    u.frame(1.0 / 30.0, &mut scene, Some(p), false);
                }
                continue;
            }
            if let Some(kname) = keys.strip_prefix("key=")
                && let Some(u) = ui.as_mut()
            {
                use tsl_render::overlay::Overlay as _;
                if kname.eq_ignore_ascii_case("e") {
                    if let Some(line) = u.use_door_ahead(p) {
                        println!("{line}");
                    }
                    for _ in 0..(secs * 30.0).round() as u32 {
                        u.frame(1.0 / 30.0, &mut scene, Some(p), false);
                        if let Some(pt) = redeemed_pt.as_mut() {
                            pt.step_driven_frame(1.0 / 30.0, glam::Vec2::ZERO, false, &mut scene, p);
                        } else {
                            p.frame(&mut scene, glam::Vec2::ZERO, false, 1.0 / 30.0, true, u.walking_area());
                        }
                    }
                    continue;
                }
                let code = match kname.to_ascii_lowercase().as_str() {
                    "u" => Some(winit::keyboard::KeyCode::KeyU),
                    "i" => Some(winit::keyboard::KeyCode::KeyI),
                    "c" => Some(winit::keyboard::KeyCode::KeyC),
                    "k" => Some(winit::keyboard::KeyCode::KeyK),
                    "l" => Some(winit::keyboard::KeyCode::KeyL),
                    "j" => Some(winit::keyboard::KeyCode::KeyJ),
                    "m" => Some(winit::keyboard::KeyCode::KeyM),
                    "o" => Some(winit::keyboard::KeyCode::KeyO),
                    "p" => Some(winit::keyboard::KeyCode::KeyP),
                    "esc" | "escape" => Some(winit::keyboard::KeyCode::Escape),
                    _ => None,
                };
                if let Some(code) = code {
                    u.key(code, true, &scene, Some(p));
                    u.key(code, false, &scene, Some(p));
                }
                for _ in 0..(secs * 30.0).round() as u32 {
                    u.frame(1.0 / 30.0, &mut scene, Some(p), false);
                }
                continue;
            }
            if let Some(pt) = redeemed_pt.as_mut()
                && pt.apply_drive_token(keys, &mut scene, p)
            {
                let steps = (secs * 30.0).round() as u32;
                for _ in 0..steps {
                    if let Some(u) = ui.as_mut() {
                        use tsl_render::overlay::Overlay as _;
                        use tsl_render::window::PlaytestHook as _;
                        let cam_pos = drive_cam.as_ref().map_or(p.player.pos, |c| c.position);
                        u.set_telos_runtime_view(cam_pos, pt.player_combat_flags());
                        u.frame(1.0 / 30.0, &mut scene, Some(p), false);
                        if let Some(snap) = u.redeemed_sim_snapshot(&scene) {
                            pt.sync_sim_snapshot(&snap);
                        }
                    }
                    p.follow_input = FollowInput::default();
                    pt.step_driven_frame(1.0 / 30.0, glam::Vec2::ZERO, false, &mut scene, p);
                    if let Some(u) = ui.as_mut() {
                        use tsl_render::overlay::Overlay as _;
                        use tsl_render::window::PlaytestHook as _;
                        for sid in pt.take_sim_surrenders() {
                            u.trigger_sim_boss_surrender(sid, &mut scene);
                        }
                        for id in pt.take_sim_kills() {
                            u.kill_sim_creature(id, &mut scene);
                        }
                        for hit in pt.take_telos_sim_hits() {
                            u.on_redeemed_sim_hit(hit, &mut scene);
                        }
                        for push in pt.take_telos_force_pushes() {
                            u.on_redeemed_force_push(push, &mut scene);
                        }
                        for stun in pt.take_telos_creature_stuns() {
                            u.on_redeemed_creature_stun(stun, &mut scene);
                        }
                        if let Some((text, dur)) = pt.take_bark_request() {
                            u.show_bark(&text, dur);
                        }
                        if let Some(resref) = pt.take_medpac_use_request() {
                            let _ = u.use_medical_item(&resref);
                        }
                        if let Some(resref) = pt.take_mine_use_request() {
                            let _ = u.use_mine_item(&resref);
                        }
                        if let Some(idx) = pt.take_mandalore_implant_request() {
                            let _ = u.set_mandalore_implant(idx);
                        }
                    }
                    capture_step(&mut recorder, &scene, p, Some(pt), &options, drive_cam.as_ref())?;
                }
                continue;
            }
            // camera=freelook: Caps Lock, the free look or back (camera_view.rs), then the seconds run.
            if keys == "camera=freelook" {
                println!("{}", p.caps_lock(&scene, None));
                for _ in 0..(secs * 30.0).round() as u32 {
                    p.follow_input = FollowInput::default();
                    if let Some(pt) = redeemed_pt.as_mut() {
                        pt.step_driven_frame(1.0 / 30.0, glam::Vec2::ZERO, false, &mut scene, p);
                    } else {
                        p.frame(&mut scene, glam::Vec2::ZERO, false, 1.0 / 30.0, true, None);
                    }
                    capture_step(&mut recorder, &scene, p, redeemed_pt.as_mut(), &options, drive_cam.as_ref())?;
                }
                continue;
            }
            let walking = keys.contains("walk");
            let keys = keys.replace("walk", "");
            // pad=LX/LY[/RX/RY] (slashes: --drive splits on commas): a fake controller (gamepad.rs FakePad) holding its sticks there; read as the window reads a real one.
            let (keys, pad) = match keys.split_once("pad=") {
                Some((before, rest)) => {
                    let (spec, after) = rest.split_once(' ').unwrap_or((rest, ""));
                    let v: Vec<f32> = spec.split('/').filter_map(|n| n.parse().ok()).collect();
                    let at = |i: usize| v.get(i).copied().unwrap_or(0.0);
                    let frame = tsl_render::gamepad::PadFrame { left: (at(0), at(1)), right: (at(2), at(3)), ..Default::default() };
                    (format!("{before}{after}"), Some(tsl_render::gamepad::FakePad::holding(frame)))
                }
                None => (keys, None),
            };
            let held = |k: char| if keys.contains(k) { 1.0 } else { 0.0 };
            let mut input = glam::Vec2::new(held('c') - held('z'), held('w') - held('s'));
            let mut axis = held('d') - held('a');
            let mut tilt = 0.0;
            if let Some(mut pad) = pad {
                use tsl_render::gamepad::Pad as _;
                if let Some(frame) = pad.poll() {
                    let drive = tsl_render::gamepad::drive_input(&frame);
                    let look = tsl_render::gamepad::look_input(&frame);
                    input += glam::Vec2::new(drive.0, drive.1);
                    axis += look.0;
                    tilt = look.1;
                }
            }
            let _ = tilt;
            for _ in 0..(secs * 30.0).round() as u32 {
                let view_cam = drive_cam.clone().unwrap_or_else(|| p.camera(&default_camera));
                scene.set_view(view_cam.position, view_cam.orientation());
                if let Some(u) = ui.as_mut() {
                    use tsl_render::overlay::Overlay as _;
                    use tsl_render::window::PlaytestHook as _;
                    let cam_pos = view_cam.position;
                    let flags = redeemed_pt
                        .as_ref()
                        .map_or_else(Default::default, |pt| pt.player_combat_flags());
                    u.set_telos_runtime_view(cam_pos, flags);
                    u.frame(1.0 / 30.0, &mut scene, Some(p), false);
                }
                p.follow_input = FollowInput { axis, ..FollowInput::default() };
                if let Some(pt) = redeemed_pt.as_mut() {
                    if let Some(u) = ui.as_ref() {
                        use tsl_render::overlay::Overlay as _;
                        use tsl_render::window::PlaytestHook as _;
                        let (in_dialog, ui_capturing) = tsl_render::window::classify_overlay_input(u.input_class());
                        pt.set_overlay_state(in_dialog, ui_capturing);
                        pt.set_telos_externally_piloted(&u.telos_externally_piloted_sim_ids());
                        if let Some(snap) = u.redeemed_sim_snapshot(&scene) {
                            pt.sync_sim_snapshot(&snap);
                        }
                    }
                    pt.step_driven_frame(1.0 / 30.0, input, walking, &mut scene, p);
                    if let Some(u) = ui.as_mut() {
                        use tsl_render::overlay::Overlay as _;
                        use tsl_render::window::PlaytestHook as _;
                        for sid in pt.take_sim_surrenders() {
                            u.trigger_sim_boss_surrender(sid, &mut scene);
                        }
                        for id in pt.take_sim_kills() {
                            u.kill_sim_creature(id, &mut scene);
                        }
                        for hit in pt.take_telos_sim_hits() {
                            u.on_redeemed_sim_hit(hit, &mut scene);
                        }
                        for push in pt.take_telos_force_pushes() {
                            u.on_redeemed_force_push(push, &mut scene);
                        }
                        for stun in pt.take_telos_creature_stuns() {
                            u.on_redeemed_creature_stun(stun, &mut scene);
                        }
                        if let Some((text, dur)) = pt.take_bark_request() {
                            u.show_bark(&text, dur);
                        }
                        if let Some(resref) = pt.take_medpac_use_request() {
                            let _ = u.use_medical_item(&resref);
                        }
                        if let Some(resref) = pt.take_mine_use_request() {
                            let _ = u.use_mine_item(&resref);
                        }
                        if let Some(idx) = pt.take_mandalore_implant_request() {
                            let _ = u.set_mandalore_implant(idx);
                        }
                    }
                } else {
                    p.frame(&mut scene, input, walking, 1.0 / 30.0, true, None);
                }
                capture_step(&mut recorder, &scene, p, redeemed_pt.as_mut(), &options, drive_cam.as_ref())?;
            }
        }
        default_camera = drive_cam.clone().unwrap_or_else(|| p.camera(&default_camera));
        let at = p.player.pos;
        let playing = if let Some(pt) = redeemed_pt.as_ref() {
            format!("{} ({})", pt.active_clip_name(), pt.current_stance_label())
        } else {
            p.instance.and_then(|i| scene.instances.get(i)).map(|i| format!("{} at {:.2}x, {:.2} s in", i.animations.join("+"), i.rate, i.clock)).unwrap_or_default()
        };
        println!("drove to {:.3},{:.3},{:.3} facing {:.1}°, speed {:.2} m/s, playing {playing}", at.x, at.y, at.z, p.player.facing.to_degrees(), p.motion.drive.speed);
        if let Some((dir, mut gpu, _, mut frame_idx)) = recorder {
            if frame_idx == 0 {
                let mut cam = args.camera.clone().unwrap_or(default_camera.clone());
                cam.fov = args.fov.unwrap_or(fov);
                cam.near = args.near.unwrap_or(cam.near);
                cam.far = args.far.unwrap_or(cam.far);
                let out_path = dir.join("frame_0000.png");
                let mut opts = options.clone();
                opts.clear = scene.lighting.fog_colour;
                let mut pass = |device: &wgpu::Device, queue: &wgpu::Queue, view: &wgpu::TextureView, size: (u32, u32)| {
                    if let Some(r) = redeemed_pt.as_mut() {
                        r.draw_headless(device, queue, view, tsl_render::gpu::COLOUR_FORMAT, size, opts.gamma, &cam);
                    }
                };
                gpu.screenshot_overlaid(&scene, &cam, &opts, &out_path, &mut pass)?;
                frame_idx = 1;
            }
            println!(
                "recorded {} frame(s) ({}x{}, stride {stride}) to {} on {}",
                frame_idx, options.width, options.height, dir.display(), gpu.adapter_info.name
            );
            return Ok(());
        }
    }
    let mut camera = args.camera.clone().unwrap_or(default_camera);
    camera.fov = args.fov.unwrap_or(fov);
    camera.near = args.near.unwrap_or(camera.near);
    camera.far = args.far.unwrap_or(camera.far);
    // A conversation up: its camera.
    if args.camera.is_none()
        && let Some(c) = ui.as_ref().and_then(|u| u.camera())
    {
        camera = Camera { near: camera.near, far: camera.far, ..c.clone() };
    }
    if let Some(play) = &play {
        let p = play.player.pos;
        let (f, s) = (&play.follow, &play.follow.style);
        println!(
            "playing at {:.3},{:.3},{:.3} (radius {}, walk {} m/s, run {} m/s): W/S and Z/C run (Shift walks), A/D turn the camera, right mouse looks, G walks to the next waypoint by the pathfinder, Tab free camera",
            p.x, p.y, p.z, play.player.radius, play.player.walk_speed, play.player.run_speed
        );
        println!(
            "follow camera: distance {} height {} tilt {} (style pitch {}), eye height {:.3}, at {:.3},{:.3},{:.3} yaw {:.1} pitch {:.1}",
            s.distance, s.height, f.tilt, s.pitch, f.eye_height, f.position.x, f.position.y, f.position.z, f.look_yaw, f.look_pitch
        );
    }
    options.clear = scene.lighting.fog_colour;
    // The weather at this camera, run up to now (unless --drive's frames already ran it).
    start_weather(&mut scene, &args, &camera);
    // --vfx: the effects run --vfx-ms before a screenshot (frames of 1/30 s).
    if !args.vfx.is_empty() && args.screenshot.is_some() && ui.is_none() {
        let frames = (args.vfx_ms / 1000.0 * 30.0).round() as u32;
        let mut shake = [0.0f32; 2];
        for _ in 0..frames {
            let t = scene.time + 1.0 / 30.0;
            // The module's camera shake (follow.rs ModuleShake), before the scene's frame.
            if let Some(offsets) = scene.vfx.shake.frame(1.0 / 30.0, true, &mut || scene.rand.rand()) {
                shake = offsets;
            }
            scene.update(t);
        }
        // The stick camera's look adds the last offsets.
        if shake != [0.0; 2] {
            camera.yaw += shake[0];
            camera.pitch += shake[1];
            println!("vfx: camera shake offsets yaw {} pitch {} (module shake {:?})", shake[0], shake[1], scene.vfx.shake);
        }
        for line in &scene.vfx.log {
            println!("vfx: {line}");
        }
        println!("vfx: after {} ms: {:?}", args.vfx_ms, scene.vfx.running());
    }
    if let Some(frames) = args.bench {
        let mut gpu = match bg_gpu_handle.take() {
            Some(handle) => handle.join().map_err(|_| "GPU startup thread panicked".to_string())??,
            None => {
                let instance = tsl_render::gpu::preferred_wgpu_instance();
                pollster::block_on(Gpu::new(&instance, None, args.samples))?
            }
        };
        options.glow = gpu.initialize_frame_buffer_modifications(options.glow);
        let pack_models = redeemed_pack.as_ref().map(|p| p.manifest.resolved_model_overrides());
        tsl_render::env_overhaul::apply_env_models_for_scene(&mut gpu, &scene, pack_models.as_ref());
        gpu.load_scene(&scene);
        gpu.prewarm_targets(options.width, options.height, tsl_render::gpu::COLOUR_FORMAT);
        let mut scene = scene;
        let walk_profile = std::env::var("PR_PROFILE_WALK").is_ok_and(|v| !v.is_empty() && v != "0");
        if walk_profile && play.is_some() {
            use tsl_render::overlay::Overlay as _;
            use tsl_render::window::PlaytestHook as _;
            let (width, height) = (options.width.max(1), options.height.max(1));
            let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("walk_bench"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: tsl_render::gpu::COLOUR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let view = target.create_view(&Default::default());
            if let Some(u) = ui.as_mut() {
                u.resized((width, height));
                u.prewarm_renderer(&gpu.device, &gpu.queue, tsl_render::gpu::COLOUR_FORMAT, (width, height));
            }
            if let Some(pt) = redeemed_pt.as_mut() {
                pt.on_resized((width, height));
                pt.prewarm_renderer(&gpu.device, &gpu.queue, tsl_render::gpu::COLOUR_FORMAT);
            }
            gpu.flush_prewarm();
            let mut telemetry = std::env::var("REDEMPTION_TELEMETRY_PATH")
                .ok()
                .filter(|p| !p.is_empty())
                .map(|_| {
                    let mut t = tsl_render::perf_telemetry::PerfTelemetry::new();
                    let (mounted_pbr_templates, pbr_vram_mb) = gpu.mounted_pbr_summary();
                    let audit = gpu.audit_placeable_integrity(&scene, &scene.area_module, "walk_bench");
                    t.record_asset_integrity(audit);
                    t.record_area_load(tsl_render::perf_telemetry::AreaLoadEvent {
                        module: scene.area_module.clone(),
                        reason: "walk_bench".into(),
                        load_ms: 0.0,
                        load_module_ms: 0.0,
                        pbr_mount_ms: 0.0,
                        gpu_load_ms: 0.0,
                        autosave_ms: 0.0,
                        instances: scene.instances.len(),
                        items: scene.items.len(),
                        lights: scene.lights.len(),
                        emitters: scene.emitters.len(),
                        mounted_pbr_templates,
                        pbr_vram_mb,
                        gpu_adapter: gpu.adapter_info.name.clone(),
                    });
                    t
                });
            let mut play = play;
            let mut ui = ui;
            let mut pt = redeemed_pt;
            let mut last_snap: Option<tsl_render::window::SimPartySnapshot> = None;
            let mut snap_elapsed = 0.15f32;
            let dt = 1.0f32 / 60.0;
            let mut totals_ms: Vec<f64> = Vec::with_capacity(frames as usize);
            let mut records: Vec<(u32, f64, f64, f64, f64, f64, f64, f64, f64, f64, [f32; 3], f32)> =
                Vec::with_capacity(frames as usize);
            let mut sum_ui = 0.0f64;
            let mut sum_snap = 0.0f64;
            let mut sum_pre = 0.0f64;
            let mut sum_play = 0.0f64;
            let mut sum_post = 0.0f64;
            let mut sum_gpu = 0.0f64;
            let mut sum_draw = 0.0f64;
            let mut sum_wait = 0.0f64;
            let mut max_ui = 0.0f64;
            let mut max_snap = 0.0f64;
            let mut max_play = 0.0f64;
            let mut max_gpu = 0.0f64;
            let mut max_draw = 0.0f64;
            let mut max_wait = 0.0f64;
            let mut hitches = 0u32;
            let wall_start = std::time::Instant::now();
            for f in 0..frames {
                let t0 = std::time::Instant::now();
                let framed = match ui.as_mut() {
                    Some(u) => u.frame(dt, &mut scene, play.as_mut(), false),
                    None => Default::default(),
                };
                let t1 = std::time::Instant::now();
                snap_elapsed += dt;
                if pt.is_some() && snap_elapsed >= 0.15 {
                    snap_elapsed = 0.0;
                    if let (Some(u), Some(pt_ref)) = (ui.as_ref(), pt.as_mut())
                        && let Some(server) = u.server()
                    {
                        let pc_inst = play.as_ref().and_then(|p| p.instance);
                        if let Some(snap) = tsl_render::window::SimPartySnapshot::from_server(server, &scene, pc_inst)
                            && last_snap.as_ref() != Some(&snap)
                        {
                            pt_ref.sync_sim_snapshot(&snap);
                            last_snap = Some(snap);
                        }
                    }
                }
                let t2 = std::time::Instant::now();
                // Script a realistic 203tel walk + continuous 360-degree camera pan across rooms!
                let (drive_y, turn_axis) = if f < 90 {
                    (1.0f32, 0.0f32) // walk out of Apartment C3 into the Atrium
                } else if f < 210 {
                    (1.0f32, 0.65f32) // walk & pan right across the Atrium
                } else if f < 300 {
                    (0.5f32, -0.85f32) // spin left 360 degrees
                } else {
                    (1.0f32, 0.45f32) // continue walking + turning past complexes
                };
                let mut t3 = t2;
                let mut t4 = t2;
                let mut t5 = t2;
                let mut pos_tag = [0.0f32; 3];
                let mut yaw_deg = 0.0f32;
                if let Some(p) = play.as_mut() {
                    p.follow_input = FollowInput {
                        mouse_look: false,
                        turn: 0.0,
                        tilt: 0.0,
                        axis: turn_axis,
                        target_position: p.follow_input.target_position,
                    };
                    let raw = glam::Vec2::new(0.0, drive_y);
                    let inp = match pt.as_mut() {
                        Some(pt_ref) => pt_ref.pre_play_frame(dt, false, raw, false, &mut scene, p),
                        None => raw,
                    };
                    t3 = std::time::Instant::now();
                    let server = ui.as_ref().and_then(|u| u.walking_area());
                    p.view_override = framed.camera.clone();
                    let _ = p.frame(&mut scene, inp, false, dt, true, server);
                    t4 = std::time::Instant::now();
                    if let Some(pt_ref) = pt.as_mut() {
                        let _ = pt_ref.post_play_frame(dt, false, raw, &mut scene, p, None);
                    }
                    t5 = std::time::Instant::now();
                    camera = p.camera(&camera);
                    pos_tag = p.player.pos.to_array();
                    yaw_deg = p.follow.yaw;
                }
                let t6 = std::time::Instant::now();
                gpu.render(&scene, &camera, &options, &view, tsl_render::gpu::COLOUR_FORMAT);
                let t7 = std::time::Instant::now();
                if let Some(u) = ui.as_mut() {
                    u.draw(&gpu.device, &gpu.queue, &view, tsl_render::gpu::COLOUR_FORMAT, (width, height), options.gamma);
                }
                let t7b = std::time::Instant::now();
                if let Some(pt_ref) = pt.as_mut()
                    && pt_ref.is_live_enabled()
                {
                    pt_ref.draw(&gpu.device, &gpu.queue, &view, tsl_render::gpu::COLOUR_FORMAT, (width, height), options.gamma, &camera);
                }
                let t8 = std::time::Instant::now();
                if matches!(f, 5 | 50 | 100 | 200 | 300) {
                    eprintln!(
                        "  [ui-draw-sub f={f:03}] tot={:.2}ms | play_ui={:.2}ms pt_draw={:.2}ms",
                        (t8 - t7).as_secs_f64() * 1000.0,
                        (t7b - t7).as_secs_f64() * 1000.0,
                        (t8 - t7b).as_secs_f64() * 1000.0,
                    );
                }
                let _ = gpu.device.poll(wgpu::PollType::Wait);
                let t9 = std::time::Instant::now();

                let ui_ms = (t1 - t0).as_secs_f64() * 1000.0;
                let snap_ms = (t2 - t1).as_secs_f64() * 1000.0;
                let pre_ms = (t3 - t2).as_secs_f64() * 1000.0;
                let play_ms = (t4 - t3).as_secs_f64() * 1000.0;
                let post_ms = (t5 - t4).as_secs_f64() * 1000.0;
                let gpu_ms = (t7 - t6).as_secs_f64() * 1000.0;
                let draw_ms = (t8 - t7).as_secs_f64() * 1000.0;
                let wait_ms = (t9 - t8).as_secs_f64() * 1000.0;
                let tot_ms = (t9 - t0).as_secs_f64() * 1000.0;
                if let Some(telem) = telemetry.as_mut() {
                    let gpu_t = gpu.last_frame_telemetry();
                    let ov_t = ui.as_ref().map_or_default(|u| u.frame_telemetry());
                    telem.record_frame(tsl_render::perf_telemetry::FrameSample {
                        frame_index: 0,
                        elapsed_s: 0.0,
                        module: tsl_render::perf_telemetry::FixedStr::from_str_trunc(&scene.area_module),
                        player_xy: [pos_tag[0], pos_tag[1]],
                        camera_xyz: camera.position.to_array(),
                        camera_yaw: yaw_deg,
                        fps_limit: 0,
                        redeemed_combat: pt.as_ref().is_some_and(|p| p.is_live_enabled()),
                        total_ms: tot_ms as f32,
                        ui_sim_ms: ui_ms as f32,
                        sim_ms: ov_t.sim_ms,
                        ai_update_ms: ov_t.ai_update_ms,
                        path_ms: ov_t.path_ms,
                        script_ms: ov_t.script_ms,
                        client_pump_ms: ov_t.client_pump_ms,
                        hud_sync_ms: ov_t.hud_sync_ms,
                        play_ms: play_ms as f32,
                        scene_update_ms: play_ms as f32,
                        gpu_cpu_ms: gpu_t.gpu_cpu_ms,
                        gpu_prep_ms: gpu_t.prep_ms,
                        gpu_skin_ms: gpu_t.skin_ms,
                        gpu_unif_ms: gpu_t.unif_ms,
                        pbr_prepare_ms: gpu_t.pbr_prep_ms,
                        pbr_skin_ms: gpu_t.pbr_skin_ms,
                        pbr_lights_ms: gpu_t.pbr_lights_ms,
                        shadow_pass_ms: gpu_t.enc_shadow_ms,
                        main_pass_ms: gpu_t.enc_scene_ms,
                        submit_ms: gpu_t.submit_ms,
                        gui_pass_ms: draw_ms as f32,
                        present_ms: wait_ms as f32,
                        counters: tsl_render::perf_telemetry::FrameCounters {
                            instances: scene.instances.len() as u32,
                            items: scene.items.len() as u32,
                            lights: scene.lights.len() as u32,
                            emitters: scene.emitters.len() as u32,
                            vanilla_draws: gpu_t.vanilla_draws,
                            vanilla_tris: gpu_t.vanilla_tris,
                            pbr_draws: gpu_t.pbr_draws,
                            pbr_tris: gpu_t.pbr_tris,
                            shadow_draws: gpu_t.vanilla_shadow_draws + gpu_t.pbr_shadow_draws,
                            shadow_tris: gpu_t.vanilla_shadow_tris + gpu_t.pbr_shadow_tris,
                            pbr_instances: gpu_t.pbr_instances,
                            pbr_skinned_instances: gpu_t.pbr_skinned_instances,
                            pbr_skinned_verts: gpu_t.pbr_skinned_verts,
                            path_calls: ov_t.path_calls,
                            dynamic_pbr_mounts: gpu_t.dynamic_pbr_mounts,
                            pso_compiles: gpu_t.pso_compiles,
                            texture_uploads: gpu_t.texture_uploads,
                            creature_rebuilds: ov_t.creature_rebuilds,
                        },
                        causes: tsl_render::perf_telemetry::HitchCauses::default(),
                        top_stage: tsl_render::perf_telemetry::StageKind::Unknown,
                        slow_entity: ov_t.slow_entity,
                        slow_script: ov_t.slow_script,
                    });
                }
                totals_ms.push(tot_ms);
                records.push((f, tot_ms, ui_ms, snap_ms, pre_ms, play_ms, post_ms, gpu_ms, draw_ms, wait_ms, pos_tag, yaw_deg));
                sum_ui += ui_ms;
                sum_snap += snap_ms;
                sum_pre += pre_ms;
                sum_play += play_ms;
                sum_post += post_ms;
                sum_gpu += gpu_ms;
                sum_draw += draw_ms;
                sum_wait += wait_ms;
                max_ui = max_ui.max(ui_ms);
                max_snap = max_snap.max(snap_ms);
                max_play = max_play.max(play_ms);
                max_gpu = max_gpu.max(gpu_ms);
                max_draw = max_draw.max(draw_ms);
                max_wait = max_wait.max(wait_ms);
                if tot_ms > 12.0 {
                    hitches += 1;
                }
            }
            if let Some(mut telem) = telemetry {
                let _ = telem.trigger_manual_snapshot_and_toggle_echo();
                telem.flush_and_shutdown();
            }
            let wall_ms = wall_start.elapsed().as_secs_f64() * 1000.0;
            let n = totals_ms.len().max(1) as f64;
            let stats = |slice: &[f64]| -> (f64, f64, f64, f64, f64, f64) {
                if slice.is_empty() {
                    return (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
                }
                let mut s = slice.to_vec();
                s.sort_by(|a, b| a.total_cmp(b));
                let avg = s.iter().sum::<f64>() / s.len() as f64;
                let pct = |p: f64| -> f64 {
                    let idx = ((s.len() as f64 - 1.0) * p).round().clamp(0.0, (s.len() - 1) as f64) as usize;
                    s[idx]
                };
                (avg, s[0], pct(0.50), pct(0.95), pct(0.99), *s.last().unwrap())
            };
            let (all_avg, all_min, all_p50, all_p95, all_p99, all_max) = stats(&totals_ms);
            let steady = if totals_ms.len() > 1 { &totals_ms[1..] } else { &totals_ms[..] };
            let (st_avg, st_min, st_p50, st_p95, st_p99, st_max) = stats(steady);
            let steady_hitches = steady.iter().filter(|&&t| t > 12.0).count();
            eprintln!(
                "[walk-profile {} ALL f=0..{}] avg={all_avg:.2}ms ({:.0} fps) | min={all_min:.2} p50={all_p50:.2} p95={all_p95:.2} p99={all_p99:.2} max={all_max:.2}ms | hitches(>12ms)={hitches} (wall={wall_ms:.0}ms)",
                scene.area_module, frames, 1000.0 / all_avg.max(1e-6),
            );
            eprintln!(
                "[walk-profile {} STEADY f=1..{}] avg={st_avg:.2}ms ({:.0} fps) | min={st_min:.2} p50={st_p50:.2} p95={st_p95:.2} p99={st_p99:.2} max={st_max:.2}ms | hitches(>12ms)={steady_hitches}",
                scene.area_module, frames, 1000.0 / st_avg.max(1e-6),
            );
            let st_recs = if records.len() > 1 { &records[1..] } else { &records[..] };
            let sn = st_recs.len().max(1) as f64;
            let (mut s_ui, mut s_sn, mut s_pr, mut s_pl, mut s_po, mut s_gp, mut s_dr, mut s_wa) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
            let (mut m_ui, mut m_sn, mut m_pl, mut m_gp, mut m_dr, mut m_wa) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
            for r in st_recs {
                s_ui += r.2; s_sn += r.3; s_pr += r.4; s_pl += r.5; s_po += r.6; s_gp += r.7; s_dr += r.8; s_wa += r.9;
                m_ui = m_ui.max(r.2); m_sn = m_sn.max(r.3); m_pl = m_pl.max(r.5); m_gp = m_gp.max(r.7); m_dr = m_dr.max(r.8); m_wa = m_wa.max(r.9);
            }
            eprintln!(
                "[walk-buckets STEADY] avg(ms): ui_sim={:.2} snap={:.2} pt_pre={:.2} play={:.2} pt_post={:.2} gpu_cpu={:.2} ui_draw={:.2} gpu_wait={:.2} | max(ms): ui_sim={m_ui:.2} snap={m_sn:.2} play={m_pl:.2} gpu_cpu={m_gp:.2} ui_draw={m_dr:.2} gpu_wait={m_wa:.2}",
                s_ui / sn, s_sn / sn, s_pr / sn, s_pl / sn, s_po / sn, s_gp / sn, s_dr / sn, s_wa / sn,
            );
            let _ = (sum_ui, sum_snap, sum_pre, sum_play, sum_post, sum_gpu, sum_draw, sum_wait, max_ui, max_snap, max_play, max_gpu, max_draw, max_wait, n);
            let mut worst = records.clone();
            worst.sort_by(|a, b| b.1.total_cmp(&a.1));
            for &(f, tot_ms, ui_ms, snap_ms, pre_ms, play_ms, post_ms, gpu_ms, draw_ms, wait_ms, pos_tag, yaw_deg) in worst.iter().take(12) {
                eprintln!(
                    "[worst f={f:03} pos=({:.1},{:.1}) yaw={:.0}] total={tot_ms:.2}ms | ui_sim={ui_ms:.2} snap={snap_ms:.2} pt_pre={pre_ms:.2} play={play_ms:.2} pt_post={post_ms:.2} gpu_cpu={gpu_ms:.2} ui_draw={draw_ms:.2} gpu_wait={wait_ms:.2}",
                    pos_tag[0], pos_tag[1], yaw_deg
                );
            }
            tsl_render::texture_upgrade::flush_disk_cache_writes();
            return Ok(());
        }
        let ms = gpu.bench(&mut scene, &camera, &options, frames);
        println!("{frames} frames at {}x{}: {ms:.2} ms per frame ({:.0} fps) on {}", options.width, options.height, 1000.0 / ms, gpu.adapter_info.name);
        tsl_render::texture_upgrade::flush_disk_cache_writes();
        return Ok(());
    }
    if let Some(path) = &args.screenshot {
        // --scripts: the simulation runs --time seconds first (frames of 1/30 s).
        if let Some(ui) = ui.as_mut() {
            for _ in 0..(args.time * 30.0) as u32 {
                play_ui::tick(ui, &mut play, &mut scene, 1.0 / 30.0);
            }
            if args.camera.is_none()
                && let Some(c) = ui.camera()
            {
                camera = Camera { near: camera.near, far: camera.far, ..c.clone() };
            } else if args.camera.is_none()
                && let Some(p) = play.as_ref()
            {
                camera = p.camera(&camera);
            }
        } else if let (Some(module), true) = (&module, args.scripts) {
            let mut world = scripted_world(&game, args.save.as_deref(), module, &scene, play.as_ref().and_then(|p| p.instance))?;
            for _ in 0..(args.time * 30.0) as u32 {
                world(1.0 / 30.0, &mut scene);
            }
            let t = scene.time;
            scene.update(t);
        }
        // When `--camera`/`--look` overrides the viewpoint for `--screenshot`, refresh line-of-sight
        // occlusion from the requested camera position so distant objects framed by `--look` are not
        // left culled by the player/dialogue camera.
        if args.camera.is_some() {
            scene.camera_at = Some(camera.position);
            let t = scene.time;
            scene.update(t + 0.5);
        }
        if let Some(ui) = ui.as_mut().filter(|_| redeemed_pt.is_none()) {
            let res = shots.take(ui, &scene, &camera, &options, path);
            tsl_render::texture_upgrade::flush_disk_cache_writes();
            return res;
        }
        let t_gpu_start = std::time::Instant::now();
        let mut gpu = match bg_gpu_handle.take() {
            Some(handle) => handle.join().map_err(|_| "GPU startup thread panicked".to_string())??,
            None => {
                let instance = tsl_render::gpu::preferred_wgpu_instance();
                pollster::block_on(Gpu::new(&instance, None, args.samples))?
            }
        };
        let t_after_gpu_init = std::time::Instant::now();
        // InitializeFrameBufferModifications' gate on the Frame Buffer option (fb_init.rs): the reference card's arm.
        options.glow = gpu.initialize_frame_buffer_modifications(options.glow);
        let pack_models = redeemed_pack.as_ref().map(|p| p.manifest.resolved_model_overrides());
        tsl_render::env_overhaul::apply_env_models_for_scene(&mut gpu, &scene, pack_models.as_ref());
        let t_after_env_glb = std::time::Instant::now();
        gpu.load_scene(&scene);
        let t_after_gpu_load = std::time::Instant::now();
        if args.effects.is_empty() {
            if let Some(pt) = redeemed_pt.as_mut() {
                use tsl_render::overlay::Overlay as _;
                use tsl_render::window::PlaytestHook as _;
                let cam_ref = &camera;
                let ui_capturing = ui.as_ref().is_some_and(|u| matches!(u.input_class(), tsl_render::gamepad::Class::Gui | tsl_render::gamepad::Class::Dialog));
                let hide_vanilla_hud = pt.wants_combat_hud();
                let hide_vanilla_action_bar = pt.wants_hide_vanilla_action_bar();
                let mut ui_opt = ui.as_mut();
                let mut pass = |device: &wgpu::Device, queue: &wgpu::Queue, view: &wgpu::TextureView, size: (u32, u32)| {
                    if let Some(u) = ui_opt.as_deref_mut() {
                        u.set_hide_vanilla_hud(hide_vanilla_hud);
                        u.set_hide_vanilla_action_bar(hide_vanilla_action_bar);
                        u.draw(device, queue, view, tsl_render::gpu::COLOUR_FORMAT, size, options.gamma);
                    }
                    if !ui_capturing {
                        pt.draw_headless(device, queue, view, tsl_render::gpu::COLOUR_FORMAT, size, options.gamma, cam_ref);
                    }
                };
                gpu.screenshot_overlaid(&scene, &camera, &options, path, &mut pass)?;
            } else {
                gpu.screenshot(&scene, &camera, &options, path)?;
            }
        } else {
            let mut resources = tsl_render::resources::Resources::new(&game, None, &args.texture_pack).map_err(|e| format!("--effect: {e}"))?;
            let blur = tsl_render::effects::configure(&mut gpu, &mut resources, &args.effects, (options.width, options.height))?;
            let earlier = if blur { tsl_render::effects::blur_cameras(&camera, 6) } else { Vec::new() };
            gpu.screenshot_after(&scene, &earlier, &camera, &options, path)?;
        }
        if std::env::var("PR_LOG_LOAD_TIMING").is_ok_and(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
        }) {
            eprintln!(
                "load timing [main screenshot]: res={:.1}ms area+scene={:.1}ms gpu_init={:.1}ms env_glb={:.1}ms gpu_load={:.1}ms render+png={:.1}ms total={:.1}ms",
                (t_after_res - t_run_start).as_secs_f64() * 1000.0,
                (t_gpu_start - t_after_res).as_secs_f64() * 1000.0,
                (t_after_gpu_init - t_gpu_start).as_secs_f64() * 1000.0,
                (t_after_env_glb - t_after_gpu_init).as_secs_f64() * 1000.0,
                (t_after_gpu_load - t_after_env_glb).as_secs_f64() * 1000.0,
                t_after_gpu_load.elapsed().as_secs_f64() * 1000.0,
                t_run_start.elapsed().as_secs_f64() * 1000.0,
            );
        }
        println!(
            "wrote {} ({}x{}, {} meshes, {} lights) --camera {} --fov {} --gamma {:.4} on {}",
            path.display(),
            options.width,
            options.height,
            scene.items.len(),
            scene.lights.len(),
            camera.describe(),
            camera.fov,
            options.gamma,
            gpu.adapter_info.name
        );
        tsl_render::texture_upgrade::flush_disk_cache_writes();
        return Ok(());
    }
    if let (true, Some(out), Some(save_dir), Some(play)) = (args.save_now, &args.save_to, &args.save, &play) {
        println!("{}", savegame::quicksave(&game, save_dir, out, play, ui.as_ref().map(|u| &u.sim.runner.server))?);
        return Ok(());
    }
    let mut world = match (&module, args.scripts && ui.is_none()) {
        (Some(module), true) => Some(scripted_world(&game, args.save.as_deref(), module, &scene, play.as_ref().and_then(|p| p.instance))?),
        _ => None,
    };
    let mut viewer = Viewer::new(scene, camera, options, title);
    // The module camera's field of view, which --play's camera keeps after a conversation's camera (the
    // camera above may be one).
    viewer.set_play_fov(args.fov.unwrap_or(fov));
    viewer.world = world.take();
    // The focus pause is a setting, off unless asked for (focus.rs `pause_setting`).
    {
        let ini = std::fs::read_to_string(args.ini.clone().unwrap_or_else(|| game.join("swkotor2.ini"))).unwrap_or_default();
        let in_ini = movie_ini::value(&ini, "Game Options", "PauseOnFocusLoss").is_some_and(|v| movie_ini::atoi(v) != 0);
        viewer.focus_pause = tsl_render::focus::pause_setting(std::env::var("TSL_FOCUS_PAUSE").ok().as_deref(), args.focus_pause, in_ini);
    }
    // A controller, when --play has a player to drive and gilrs finds one (gamepad.rs; --no-pad leaves it out).
    viewer.play = play;
    #[cfg(feature = "pad")]
    if viewer.play.is_some() && !args.no_pad {
        if let Some(pad) = tsl_render::gamepad::GilrsPad::new() {
            use tsl_render::gamepad::Pad as _;
            let name = pad.name();
            println!("pad: gilrs is up{}", if name.is_empty() { ", no controller yet (one plugged in later is taken)".to_string() } else { format!(", {name}") });
            viewer.pad = Some(Box::new(pad));
        } else {
            println!("pad: gilrs could not start; no controller");
        }
    }
    // The standalone input layer beside the viewer's own input: fed the window's keys, mouse
    // and pad, GetEvents once a frame; TSL_INPUT_TRACE=1 prints each event it hands out.
    if viewer.play.is_some() {
        let pads: Vec<_> = viewer.pad.as_ref().filter(|p| !p.name().is_empty()).map(|p| tsl_render::exo_backend::pad_info(&p.name(), p.ids())).into_iter().collect();
        match tsl_render::exo_backend::ExoFeed::from_install(&game, &pads, args.height as i32) {
            Ok(mut feed) => {
                feed.trace = std::env::var("TSL_INPUT_TRACE").is_ok_and(|v| v != "0");
                println!("{}{}", feed.header(), if feed.trace { "; TSL_INPUT_TRACE: each event printed" } else { "" });
                viewer.exo = Some(feed);
            }
            Err(e) => println!("input: the standalone input layer is not fed ({e})"),
        }
    }
    let saves = args.saves.clone().unwrap_or_else(default_user_saves_dir);
    viewer.overlay = ui.map(|mut u| {
        u.forget_renderers();
        u.set_saves(&saves);
        Box::new(u) as Box<dyn Overlay>
    });
    // The save and load screen's session: what the running game stands on (loadgame.rs).
    if viewer.overlay.is_some()
        && let Some(session) = session.clone()
    {
        let (s1, s2) = (session.clone(), session);
        let rp_on_load = redeemed_pack.clone();
        viewer.save_slot = Some(Box::new(move |request, play, server, tga| s1.borrow_mut().save(request, play, server, tga)));
        viewer.load_save = Some(Box::new(move |dir| {
            let mut opened = s2.borrow_mut().open(dir)?;
            if let Some(pack) = &rp_on_load {
                opened.arrival.scene.set_vfx_anim_packs(Some(pack.registry.clone()));
                if opened.ui.sim.client.is_none() && opened.ui.sim.pc != tsl_nwscript::commands::INVALID {
                    opened.ui.sim.player_redraw = true;
                    for line in opened.ui.sim.follow_control(&mut opened.arrival.scene, Some(&mut opened.arrival.play)) {
                        println!("{line}");
                    }
                }
                opened.ui.set_hide_vanilla_hud(false);
                opened.ui.set_hide_vanilla_action_bar(false);
            }
            let loaded_module = opened.ui.sim.runner.server.module.name.clone();
            crate::coop::host_reloaded_save(Some(&mut opened.ui.sim), &loaded_module);
            Ok(tsl_render::player::Loaded { arrival: opened.arrival, overlay: Box::new(opened.ui) })
        }));
        viewer.quicksave = args.save_to.is_none();
    }
    if let (Some(out), Some(save_dir)) = (&args.save_to, &args.save) {
        let (game, save_dir, out) = (game.clone(), save_dir.clone(), out.clone());
        viewer.save_game = Some(Box::new(move |play: &Play, server| savegame::quicksave(&game, &save_dir, &out, play, server)));
    }
    // --sound: step the already-opened area sound after each frame and coordinate load-screen audio.
    if let Some(s) = &sound {
        let s_frame = s.clone();
        viewer.on_frame = Some(Box::new(move |scene, camera, play| {
            if let Ok(mut s) = s_frame.try_borrow_mut() {
                s.frame(scene, camera, play);
            }
        }));
        let s_flush = s.clone();
        viewer.flush_sound = Some(Box::new(move |scene| {
            if let Ok(mut s) = s_flush.try_borrow_mut() {
                s.flush_takeover_calls(scene);
            }
        }));
        let s_prep = s.clone();
        viewer.prepare_load_sound = Some(Box::new(move || {
            if let Ok(mut s) = s_prep.try_borrow_mut() {
                s.clear_for_loading();
            }
        }));
        let s_enter = s.clone();
        viewer.enter_sound = Some(Box::new(move |m| {
            if let Ok(mut s) = s_enter.try_borrow_mut() {
                s.enter(m);
            }
        }));
    }
    if let Some(traveller) = traveller {
        let load_game = game.clone();
        let pack = args.texture_pack.clone();
        let session = session.clone();
        let rp = redeemed_pack.clone();
        viewer.load_module = Some(Box::new(move |destination: &Destination, from: &tsl_render::window::Play| {
            // The player the session stands on (a save loaded since changes it).
            let traveller = session.as_ref().map_or_else(|| traveller.clone(), |s| s.borrow().traveller.clone());
            let arrival = travel_to_with_redeemed(&load_game, &pack, destination, from, &traveller, rp.as_ref())?;
            if let Some(s) = &session {
                s.borrow_mut().module = destination.module.to_ascii_lowercase();
            }
            Ok(arrival)
        }));
    }
    if !args.hot_reload_resume
        && let Some(mod_name) = &current_module
        && viewer.overlay.as_deref().is_some_and(|o| o.wait_on_load_screen())
    {
        // `Sound::open` already started `mod_name`'s music above -- keep it playing continuously
        // through the loading screen and past confirmation without clearing or resetting it.
        if let Some(o) = viewer.overlay.as_mut() {
            o.loading(tsl_render::overlay::Loading::Show { module: mod_name, saving: false });
            o.loading(tsl_render::overlay::Loading::Ready);
        }
    }
    if args.hot_reload_resume
        && let Some(o) = viewer.overlay.as_mut()
    {
        o.show_bark("HOT-RELOAD COMPLETE", 2.5);
    }
    if is_interactive_play && viewer.overlay.is_some() && viewer.save_slot.is_some() {
        viewer.hot_reload_ctx = Some(tsl_render::hot_reload::ResumeContext {
            game: Some(game.clone()),
            saves_dir: saves.clone(),
            ini: args.ini.clone(),
            width: args.width,
            height: args.height,
            sound: args.sound,
            texture_pack: (args.texture_pack != DEFAULT_TEXTURE_PACK).then(|| args.texture_pack.clone()),
            client: args.client.map(|c| c.name().to_string()),
            redeemed_pack: args.redeemed_pack.clone(),
            no_redeemed: args.no_redeemed,
            samples: (args.samples != 4).then_some(args.samples),
            glow: args.glow,
            soft_shadows: args.soft_shadows,
            fog: match args.fog {
                FogMode::Game => None,
                FogMode::Off => Some("off".to_string()),
                FogMode::FlatOnly => Some("flat".to_string()),
            },
            gamma: args.gamma,
            gpu_class: match args.gpu_class {
                tsl_render::render_states::GpuClass::Amd => None,
                tsl_render::render_states::GpuClass::NoNv2x => Some("no-nv2x".to_string()),
            },
            focus_pause: args.focus_pause,
            no_pad: args.no_pad,
            no_weather: !args.weather,
            no_lightning: !args.lightning,
            powered: args.powered,
            dx12: args.dx12,
            xbox_dev: args.xbox_dev,
            swg_dir: args.swg_dir.clone(),
            resources: args.resources.clone(),
        });
    }
    if let Some(pack) = &redeemed_pack {
        viewer.redeemed_models = pack.manifest.resolved_model_overrides();
    }
    if let Some(pt) = redeemed_pt {
        use tsl_render::window::PlaytestHook as _;
        let live_on = pt.is_live_enabled();
        let hide_vanilla_hud = live_on && pt.wants_combat_hud();
        let hide_vanilla_action_bar = live_on && pt.wants_hide_vanilla_action_bar();
        viewer.playtest = Some(Box::new(pt));
        let save_ini = args.ini.clone();
        viewer.on_redeemed_toggle_save = Some(Box::new(move |enabled| {
            if let Err(e) = client_options::save_redeemed_combat_pref(save_ini.as_deref(), enabled) {
                eprintln!("redeemed: mod preferences save failed: {e}");
            }
        }));
        if let Some(o) = viewer.overlay.as_mut() {
            o.set_redeemed_combat_active(live_on, true);
            o.set_hide_vanilla_hud(hide_vanilla_hud);
            o.set_hide_vanilla_action_bar(hide_vanilla_action_bar);
        }
    } else if let Some(o) = viewer.overlay.as_mut() {
        o.set_redeemed_combat_active(false, false);
    }
    viewer.run()
}

/// --scripts in the window: tsl-sim's server for the save (or the module from its templates),
/// its load run, then each frame the server's frame (events, AI updates: scripts and action
/// queues) for the frame's time; each creature the scene shows (by its tsl-world id; not the
/// player's own, which the keys drive) put where the simulation has it, facing its way,
/// walking, running or standing as its walk animation says. Routines the simulation doesn't
/// model answer empty values instead of stopping their scripts (tsl-sim's Lenient).
fn scripted_world(game: &std::path::Path, save: Option<&std::path::Path>, module: &str, scene: &Scene, player: Option<usize>) -> Result<Box<dyn FnMut(f32, &mut Scene)>, String> {
    use std::collections::HashMap;
    let server = match save {
        Some(save) => tsl_sim::server::Server::load_save(game, save)?,
        None => tsl_sim::server::Server::load_module(game, module)?,
    };
    let defs = tsl_sim::script::definitions(game)?;
    let mut runner = tsl_sim::script::Runner::new(server, defs);
    let mut lenient = tsl_sim::script::Lenient::new(&runner.scripts.defs);
    // The scene's creatures by where both placed them (the ids differ: the scene numbers its
    // objects without the module's and the area's own): each simulated creature takes the
    // nearest unclaimed creature of the scene within half a metre.
    let mut free: Vec<(usize, Vec3)> = scene
        .instances
        .iter()
        .enumerate()
        .filter(|(i, inst)| inst.attach.is_none() && inst.placed.kind == ObjectKind::Creature && Some(*i) != player)
        .map(|(i, inst)| (i, Vec3::from(inst.placed.position)))
        .collect();
    let mut instances: HashMap<u32, usize> = HashMap::new();
    if let Some(area) = runner.server.area.as_ref() {
        for &id in &area.list {
            let Some(c) = area.creature(id) else { continue };
            let at = Vec3::from(c.data.object.position());
            let nearest = free.iter().enumerate().min_by(|a, b| a.1.1.distance(at).total_cmp(&b.1.1.distance(at)));
            if let Some((k, &(i, p))) = nearest
                && p.distance(at) < 0.5
            {
                instances.insert(id.0, i);
                free.remove(k);
            }
        }
    }
    println!("scripts: {} creatures of the scene follow the simulation", instances.len());
    // The doors likewise, for their animations when the simulation opens or closes them.
    let mut free_doors: Vec<(usize, Vec3)> = scene
        .instances
        .iter()
        .enumerate()
        .filter(|(_, inst)| inst.attach.is_none() && inst.placed.kind == ObjectKind::Door)
        .map(|(i, inst)| (i, Vec3::from(inst.placed.position)))
        .collect();
    let mut doors: HashMap<u32, (usize, u8)> = HashMap::new();
    if let Some(area) = runner.server.area.as_ref() {
        for &id in &area.list {
            let Some(Thing::Door(d)) = area.get(id) else { continue };
            let at = Vec3::from(d.object.position());
            if let Some(k) = free_doors.iter().position(|&(_, p)| p.distance(at) < 0.01) {
                doors.insert(id.0, (free_doors.remove(k).0, d.current_open_state));
            }
        }
    }
    tsl_sim::load::run_load(&mut runner, 0, &mut lenient);
    let mut shown: HashMap<u32, u32> = HashMap::new();
    let gait = tsl_render::motion::Gait::default();
    Ok(Box::new(move |dt: f32, scene: &mut Scene| {
        runner.frame((dt as f64 * 1e6) as u64, &mut lenient);
        let Some(area) = runner.server.area.as_ref() else { return };
        for (&id, (instance, shown_state)) in doors.iter_mut() {
            let Some(Thing::Door(d)) = area.get(tsl_world::ObjectId(id)) else { continue };
            if d.current_open_state != *shown_state {
                let was = std::mem::replace(shown_state, d.current_open_state);
                let (once, then): (&[&str], &[&str]) = match (was, d.current_open_state) {
                    (_, tsl_sim::door::OPEN_FRONT) => (&["opening1"], &["opened1"]),
                    (_, tsl_sim::door::OPEN_BACK) => (&["opening2"], &["opened2"]),
                    (tsl_sim::door::OPEN_BACK, _) => (&["closing2"], &["closed"]),
                    _ => (&["closing1"], &["closed"]),
                };
                scene.play_once(*instance, once, then, &["door"]);
            }
        }
        for (&id, &instance) in &instances {
            let Some(c) = area.creature(tsl_world::ObjectId(id)) else { continue };
            let o = c.data.object.orientation();
            let state = runner.server.state(id);
            let animation = state.map_or(0, |s| s.motion.animation);
            let server = (shown.insert(id, animation) != Some(animation)).then_some(animation as u16);
            // As the client shows a creature the server moves (client_anim.rs).
            scene.drive_creature(instance, &gait, Vec3::from(c.data.object.position()), o[1].atan2(o[0]), server, state.map(|s| s.motion.running), (1.7, 5.4), dt);
        }
    }))
}

/// The brightness exponent the game applies before every SwapBuffers (a POW
/// fragment program over the frame): CClientOptions::GetGammaSetting maps the ini's
/// Brightness b to max - min(b + 15, 100) / 100 * (max - min), with the options screen's
/// bounds 2.0 and 0.23 (it computes 2.0 - v / 100 * 1.77). Brightness 57 gives 0.7256.
fn ini_gamma(game: &std::path::Path) -> f32 {
    match ini_number(game, "Graphics Options", "Brightness") {
        Some(b) if b >= 0.0 => 2.0 - ((b as u32 + 15).min(100) as f32 / 100.0) * 1.77,
        _ => 1.0,
    }
}

/// An image file as PNG, top row first (the stored rows are bottom first for GL).
fn convert(input: &std::path::Path, output: &std::path::Path) -> Result<(), String> {
    let data = std::fs::read(input).map_err(|e| format!("{}: {e}", input.display()))?;
    let ext = input.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let texture = tsl_formats::texture::Texture::parse(&ext, &data).map_err(|e| e.to_string())?;
    let rgba = texture.rgba(0, 0).map_err(|e| e.to_string())?;
    let row = texture.width as usize * 4;
    let flipped: Vec<u8> = rgba.chunks_exact(row).rev().flatten().copied().collect();
    tsl_render::gpu::write_png(output, texture.width, texture.height, &flipped)?;
    println!("wrote {} ({}x{})", output.display(), texture.width, texture.height);
    Ok(())
}

/// A position and a facing direction (x, y).
type Spot = ([f32; 3], [f32; 2]);

/// The player --play walks: where they stand and face, their appearance.2da row, and their
/// creature among the area's objects.
#[derive(Clone)]
struct Spawn {
    spot: Spot,
    appearance: Option<usize>,
    object: Option<usize>,
    /// The player's creature, and the party members following it (the save's), which a
    /// transition takes to its destination.
    creature: Option<tsl_world::Creature>,
    party: Vec<tsl_world::Creature>,
}

/// The appearance a stand-in player gets without a save.
const STAND_IN_APPEARANCE: &str = "P_MAL_A_MED_01";
/// The player's id in the walk tests: none of the area's (the player isn't one of the
/// simulation's objects yet), so no creature is passed over as the player.
const PLAYER: u32 = tsl_walkmesh::NO_OBJECT;

/// A save's module state into the area, through tsl-world: the saved .git's objects (their ids
/// carrying on from module.ifo's counters), the player (module.ifo Mod_PlayerList) and the party
/// members (PARTYTABLE.res members, their availnpcN.utc in SAVEGAME.sav, which hold where they
/// stand). Returns the player.
/// The scene's weather (src/weather.rs) as the flags say, with a save's CurrentWeather and
/// WeatherStarted.
fn prepare_weather(scene: &mut Scene, args: &Args, git: Option<&[u8]>) {
    if !args.weather {
        scene.weather = None;
        return;
    }
    let Some(w) = scene.weather.as_mut() else { return };
    w.hold_lightning = !args.lightning;
    if let Some((current, started)) = git.and_then(tsl_render::weather::saved) {
        w.restore(current, started);
    }
}

/// The weather at the camera, warmed up when no frame has run it yet.
fn start_weather(scene: &mut Scene, args: &Args, camera: &Camera) {
    scene.set_view(camera.position, camera.orientation());
    scene.warm_weather();
    if args.info
        && let Some(w) = &scene.weather
    {
        let s = &w.settings;
        println!(
            "weather: rain {} snow {} lightning {} wind {} (server type {} started {}), shown type {}",
            s.chance_rain, s.chance_snow, s.chance_lightning, s.wind_power, w.server.current, w.server.started, w.shown
        );
    }
}

fn load_save_objects(
    res: &mut Resources,
    area: &mut Area,
    save: &tsl_formats::save::Save,
) -> Result<Option<Spawn>, String> {
    use tsl_formats::ResType;
    use tsl_world::gff::{File, Reader};
    let state = save.current_module().map_err(|e| e.to_string())?;
    let from_fallback = state.is_none();
    let ifo = match &state {
        Some(state) => {
            let raw = |entry: Option<&tsl_formats::archive::Entry>| -> Result<Option<Vec<u8>>, String> {
                entry.map(|e| state.erf.read(e).map(<[u8]>::to_vec).map_err(|e| e.to_string())).transpose()
            };
            let ifo = raw(state.erf.find("module", ResType(2014)))?;
            let ifo_file = ifo.as_deref().and_then(File::new);
            let mut ids = ifo_file.as_ref().map(|f| tsl_world::ObjectIds::from_ifo(f, 0)).unwrap_or_default();
            if let Some(git) = raw(state.erf.entries.iter().find(|e| e.restype == ResType(2023)))? {
                area.load_objects(res, &git, true, &mut ids);
            }
            ifo
        }
        None => tsl_sim::server::Server::fallback_player_ifo(save),
    };
    let ifo = ifo.as_deref().and_then(File::new);
    let mut ids = ifo.as_ref().map(|f| tsl_world::ObjectIds::from_ifo(f, 0)).unwrap_or_default();
    let rules = tsl_render::area::world_rules(res);
    let mut player = None;
    if let Some(ifo) = &ifo
        && let Some(list) = ifo.list(0, b"Mod_PlayerList")
        && let Some(pc) = ifo.list_element(&list, 0)
    {
        let (c, _) = tsl_world::git::load_saved_creature(ifo, pc, &mut ids, &res.resman, &tsl_world::NoTalk, &rules);
        let object = area.objects.len();
        area.add_creature(res, &c);
        let spot = if from_fallback && let Some(entry) = area.entry {
            entry
        } else {
            let [x, y, _] = c.object.orientation();
            (c.object.position(), [x, y])
        };
        player = Some(Spawn {
            spot,
            appearance: Some(c.stats.appearance_type as usize),
            object: (area.objects.len() > object).then_some(object),
            creature: Some(c.clone()),
            party: Vec::new(),
        });
    }
    if let (Some(party), Some(game)) = (&save.party, &save.game) {
        for member in &party.members {
            let name = format!("availnpc{}", member.npc);
            let Some(entry) = game.archive.find(&name, ResType(2027)) else { continue };
            let utc = game.archive.read(entry).map_err(|e| e.to_string())?.to_vec();
            if let Some(f) = File::new(&utc) {
                let (c, _) = tsl_world::git::load_saved_creature(&f, 0, &mut ids, &res.resman, &tsl_world::NoTalk, &rules);
                area.add_creature(res, &c);
                if let Some(player) = &mut player {
                    player.party.push(c);
                }
            }
        }
    }
    Ok(player)
}

/// True when `module` is the Dantooine Arena combat sandbox (`601dan`), which boots the
/// Level 20 3-member Jedi sandbox party; all other modules boot authentic campaign flow.
fn is_arena_sandbox_module(module: Option<&str>) -> bool {
    module.is_some_and(|m| m.eq_ignore_ascii_case("601dan"))
}

/// A player character at the module's entry point, for --play without a save: appearance.2da's
/// STAND_IN_APPEARANCE row with its default body and head.
fn stand_in(res: &mut Resources, area: &mut Area, (position, direction): Spot, redeemed: bool) -> Spawn {
    let appearance = res
        .table("appearance")
        .and_then(|t| (0..t.rows()).find(|&row| t.get(row, "label").is_some_and(|l| l.eq_ignore_ascii_case(STAND_IN_APPEARANCE))));
    let mut object = None;
    let mut creature = None;
    if let Some(row) = appearance {
        let mut pc = tsl_world::Creature::new(tsl_world::INVALID);
        pc.stats.appearance_type = row as u16;
        if redeemed {
            redeemed_playtest::equip_redeemed_stand_in(res, &mut pc);
        }
        pc.object.set_position(position.map(f32::to_bits), false);
        pc.object.set_orientation([direction[0], direction[1], 0.0].map(f32::to_bits));
        let before = area.objects.len();
        area.add_creature(res, &pc);
        object = (area.objects.len() > before).then_some(before);
        creature = Some(pc);
    }
    Spawn { spot: (position, direction), appearance, object, creature, party: Vec::new() }
}

/// Authentic unarmed campaign stand-in (e.g. waking up in Peragus Medical Bay `101per`):
/// real head `pmha01`, no Jedi robes, no lightsaber.
fn stand_in_campaign_exile(res: &mut Resources, area: &mut Area, (position, direction): Spot) -> Spawn {
    let appearance = res
        .table("appearance")
        .and_then(|t| (0..t.rows()).find(|&row| t.get(row, "label").is_some_and(|l| l.eq_ignore_ascii_case(STAND_IN_APPEARANCE))));
    let mut object = None;
    let mut creature = None;
    if let Some(row) = appearance {
        let mut pc = tsl_world::Creature::new(tsl_world::INVALID);
        pc.stats.appearance_type = row as u16;
        pc.stats.head = 1;
        pc.stats.duplicating_head = 0xff;
        pc.object.set_position(position.map(f32::to_bits), false);
        pc.object.set_orientation([direction[0], direction[1], 0.0].map(f32::to_bits));
        let before = area.objects.len();
        area.add_creature(res, &pc);
        object = (area.objects.len() > before).then_some(before);
        creature = Some(pc);
    }
    Spawn { spot: (position, direction), appearance, object, creature, party: Vec::new() }
}

/// --play's state: the area's walkmesh, the player on it (radius and speeds from its
/// appearance), its creature in the scene, and the follow camera behind it.
fn play(res: &mut Resources, area: &mut Area, scene: &mut Scene, spawn: Spawn, camera_options: CameraOptions) -> Result<Play, String> {
    // The simulation's area when the objects were placed (doors, placeables and creatures in
    // the way), else the walkmesh alone.
    let world = match area.sim.take() {
        Some(sim) => World::Sim(Box::new(sim)),
        None => {
            let mut wm = tsl_render::walk::load(res, &area.layout).map_err(|e| format!("walkmesh: {e}"))?;
            if area.name.eq_ignore_ascii_case("207tel") && !tsl_sim::server::is_classic_vanilla_only() {
                tsl_sim::phase_a::append_telos_ring_walkmesh(&mut wm);
            }
            if !tsl_sim::server::is_classic_vanilla_only() {
                if area.name.eq_ignore_ascii_case("202tel") {
                    tsl_sim::telos_tsf_dispatch::append_tsf_back_offices_walkmesh(&mut wm);
                }
                if area.name.eq_ignore_ascii_case("201tel") || area.name.eq_ignore_ascii_case("202tel") {
                    tsl_sim::citadel_hangar_shop::append_vehicle_yard_walkmesh(&mut wm);
                    tsl_sim::citadel_offgrid_rooms::append_offgrid_rooms_walkmesh(&mut wm);
                }
            }
            if area.name.eq_ignore_ascii_case("261tel") {
                tsl_sim::polar_vision::append_polar_vision_walkmesh(&mut wm);
            }
            if area.name.eq_ignore_ascii_case("003ebo") {
                tsl_sim::telos_ambush::append_exchange_cargo_walkmesh(&mut wm);
            }
            tsl_sim::phase_d::append_swoop_paddock_walkmesh(&area.name, &mut wm);
            World::Walls(wm)
        }
    };
    let (position, direction) = spawn.spot;
    let facing = if direction == [0.0, 0.0] { 0.0 } else { direction[1].atan2(direction[0]) };
    let mut player = PlayerController::new(Vec3::from(position), facing);
    if let (Some(row), Some(appearance), Some(speeds)) = (spawn.appearance, res.table("appearance"), res.table("creaturespeed")) {
        player = player.with_appearance(&appearance, &speeds, row);
    }
    // The player as the creature tests see it: its own id (none in the area), PERSPACE,
    // CREPERSPACE and HEIGHT as PostProcess reads them.
    let personal_space = spawn
        .appearance
        .and_then(|row| res.table("appearance")?.get(row, "creperspace")?.trim().parse::<f32>().ok())
        .unwrap_or(player.radius);
    let walker = tsl_walkmesh::Walker::new(PLAYER, player.radius, personal_space, player.height);
    player.settle(&world.walking(&walker));
    let instance = spawn
        .object
        .and_then(|o| area.objects.get(o))
        .and_then(|placed| scene.instances.iter().position(|i| i.attach.is_none() && i.placed == *placed));
    if let Some(instance) = instance {
        scene.set_transform(instance, player.pos, facing - std::f32::consts::FRAC_PI_2);
    }
    // The game's follow camera: the area's style, facing the player's way, settled against
    // the walls (the first frame runs its rays).
    let style = CameraStyle::from_table(res.table("camerastyle").as_deref(), area.lighting.camera_style.max(0) as usize);
    let eye = tsl_render::follow::eye_height(scene, instance, res.table("appearance").as_deref(), spawn.appearance);
    let mut follow = FollowCamera::new(style, camera_options, player.pos, facing, eye);
    let appearance = res.table("appearance");
    follow.frame(player.pos, Vec3::Z, &FollowInput::default(), 0.0, &world.rays_in(scene, appearance.as_deref()));
    let trap_radius = tsl_sim::trigger::trap_radius(&tsl_render::area::world_rules(res));
    // The area's path points for G's walks (none: the grid search alone).
    let points = res.read(&area.name, "pth").ok().flatten().and_then(|pth| tsl_sim::path::PathPoints::parse(&pth)).unwrap_or_default();
    let paths = tsl_sim::path::Paths::new(points);
    Ok(Play {
        player,
        world,
        walker,
        instance,
        follow,
        follow_input: FollowInput::default(),
        driving: true,
        doors: Vec::new(),
        travel: Travel::new(trap_radius),
        server_travel: false,
        route: None,
        route_detour: None,
        paths,
        waypoint: usize::MAX,
        motion: tsl_render::motion::PlayMotion::new(res.table("appearance"), res.table("camerastyle"), area.lighting.camera_style.max(0) as usize, spawn.appearance),
        modes: Default::default(),
        party_formation: None,
        pose_override: false,
        shake_offset: Vec3::ZERO,
        speed_multiplier: 1.0,
        debilitated: false,
        stealth: false,
        stealth_run: false,
        view_override: None,
    })
}

/// --travel without a server (plain --play): the player stands inside the transition trigger
/// (its corners' centre) or door (its outline's centre) tagged `tag`, as if walked there, and
/// player.rs' events take their course: the transition starting, then going TRANSITION_DELAY
/// later. The destination. (With --scripts the server's handlers decide: play_ui.rs
/// `travel_by_server`.)
fn step_into(play: &mut tsl_render::window::Play, tag: &str) -> Result<Destination, String> {
    let inside = transition_spot(play, None, tag)?;
    let from = play.player.pos;
    play.player.pos = inside;
    let first = play.travel(from, 0.0);
    let to = play.player.pos;
    first.or_else(|| play.travel(to, tsl_render::player::TRANSITION_DELAY)).ok_or(format!("--travel: {tag:?} didn't lead anywhere"))
}

/// Where --travel puts the player: inside the transition trigger (its corners' centre) or door
/// (its outline's centre) tagged `tag`, at the player's height. `server`: the server's area, which `World::Server`
/// walks on.
fn transition_spot(play: &tsl_render::window::Play, server: Option<&tsl_render::area::SimArea>, tag: &str) -> Result<Vec3, String> {
    let Some(sim) = play.world.ground(server).sim() else { return Err("--travel: no simulation (the walkmesh didn't load)".into()) };
    let tagged = |o: &tsl_world::object::Object| o.tag.eq_ignore_ascii_case(tag.as_bytes());
    let inside = sim
        .things()
        .find_map(|t| match t {
            Thing::Trigger(t) if tagged(&t.object) => {
                let corners: Vec<[f32; 3]> = t.indices.iter().filter_map(|i| t.points.get((*i)? as usize)).map(|p| p.map(f32::from_bits)).collect();
                let n = corners.len().max(1) as f32;
                Some(corners.iter().fold([0.0f32; 3], |s, c| [s[0] + c[0] / n, s[1] + c[1] / n, s[2] + c[2] / n]))
            }
            Thing::Door(d) if tagged(&d.object) => {
                let o = sim.door_outlines.get(&d.object.id)?;
                Some([(o[0][0] + o[2][0]) / 2.0, (o[0][1] + o[2][1]) / 2.0, o[0][2]])
            }
            _ => None,
        })
        .ok_or(format!("--travel: no transition trigger or door with an outline tagged {tag:?}"))?;
    Ok(Vec3::new(inside[0], inside[1], play.player.pos.z))
}

/// A transition going: `destination`'s module loaded with its objects
/// the player started where CServerExoAppInternal::MovePlayerToArea starts it (the waypoint
/// tagged LinkedTo, else module.ifo's entry point; ComputeSafeLocation within 20 of it, as
/// `from`'s walker), facing the waypoint's way, the save's party members (the first two)
/// around it in CSWPartyTable::PositionParty's formation, and the subareas it arrives in.
#[allow(dead_code)] // called by playsim.rs tests in vanilla mode
fn travel_to(game: &std::path::Path, pack: &str, destination: &Destination, from: &tsl_render::window::Play, traveller: &Spawn) -> Result<Arrival, String> {
    travel_to_with_redeemed(game, pack, destination, from, traveller, None)
}

fn travel_to_with_redeemed(
    game: &std::path::Path,
    pack: &str,
    destination: &Destination,
    from: &tsl_render::window::Play,
    traveller: &Spawn,
    redeemed: Option<&redeemed_playtest::LoadedRedeemedPack>,
) -> Result<Arrival, String> {
    let mut res = Resources::new(game, Some(&destination.module), pack).map_err(|e| e.to_string())?;
    if let Some(rp) = redeemed {
        rp.mount_into(&mut res);
    }
    let mut area = Area::load(&mut res, &destination.module, true).map_err(|e| e.to_string())?;
    let rules = tsl_render::area::world_rules(&res);
    let entry = area.entry.map_or(([0.0; 3], [1.0, 0.0, 0.0]), |(p, d)| (p, transition::facing(d)));
    let (start, facing) = match &area.sim {
        Some(sim) => {
            let waypoints = sim.things().filter_map(|t| match t {
                Thing::Waypoint(w) => Some(&w.object),
                _ => None,
            });
            transition::arrival(waypoints, &destination.tag, entry)
        }
        None => entry,
    };
    let at = area.sim.as_ref().map_or(start, |sim| sim.arrive(&from.walker, start));
    let mut spawn = Spawn { spot: (at, [facing[0], facing[1]]), object: None, party: Vec::new(), ..traveller.clone() };
    // --client messages: the travelling party is the render client's to draw (the server's 'A' records), and so is
    // every other object a 5/1 carries.
    let messages = playsim::messages();
    if let Some(c) = traveller.creature.as_ref().filter(|_| !messages) {
        let mut c = c.clone();
        c.object.set_position(at.map(f32::to_bits), false);
        c.object.set_orientation(facing.map(f32::to_bits));
        let before = area.objects.len();
        area.add_creature(&mut res, &c);
        spawn.object = (area.objects.len() > before).then_some(before);
    }
    for (slot, member) in traveller.party.iter().take(2).enumerate().filter(|_| !messages) {
        let walker = tsl_sim::walker(member, &rules);
        // PositionParty's formation is the party's own (CSWParty's offsets, which a walk that doubled back mirrors and a module
        // change keeps: the simulation hands them over each frame), the default one before the simulation has said.
        let offset = from.party_formation.map_or(transition::FORMATION[slot.min(1)], |f| f[slot.min(1)]);
        let spot = match &area.sim {
            Some(sim) => sim.follower_at(&walker, at, facing, offset),
            None => transition::follower_spot_at(offset, at, facing),
        };
        let mut m = member.clone();
        m.object.set_position(spot.map(f32::to_bits), false);
        m.object.set_orientation(facing.map(f32::to_bits));
        area.add_creature(&mut res, &m);
    }
    if messages {
        println!("{}", area.leave_out_sent().line(&destination.module));
    }
    let mut scene = Scene::build(&mut res, &area, 0.0);
    let mut play = play(&mut res, &mut area, &mut scene, spawn, ini_camera(game))?;
    if redeemed.is_some()
        && is_arena_sandbox_module(Some(&destination.module))
        && let Some(player_inst) = play.instance
    {
        let _ = redeemed_playtest::ensure_playtest_lightsaber(&mut res, &mut scene, player_inst);
    }
    scene.shadow_focus = play.instance;
    let pos = play.player.pos;
    if let World::Sim(sim) = &mut play.world {
        play.travel.arrive(sim, pos, true, 0.0);
    }
    for w in &area.warnings {
        eprintln!("warning: {w}");
    }
    println!("arrived in {} ({}) at {:.3},{:.3},{:.3}", destination.module, area.name, pos.x, pos.y, pos.z);
    let fov = camera_fov(&mut res, area.lighting.camera_style);
    Ok(Arrival { scene, play, title: format!("Project Redemption — {} ({})", destination.module, area.name), fov })
}

/// The ini's camera numbers (follow.rs): swkotor2.ini [Game Options] Keyboard Camera DPS,
/// Acceleration and Deceleration, and Mouse Sensitivity; the install's defaults otherwise.
fn ini_camera(game: &std::path::Path) -> CameraOptions {
    let d = CameraOptions::default();
    let number = |key: &str, default: f32| ini_number(game, "Game Options", key).unwrap_or(default);
    // LoadOptions' keyboard camera numbers, through the getters (CClientOptions::GetCameraKeyboardDPS ...).
    let options = client_options::ClientOptions::load(&game.join("swkotor2.ini"));
    CameraOptions { dps: options.camera_number(0), acceleration: options.camera_number(1), deceleration: options.camera_number(2), sensitivity: number("Mouse Sensitivity", d.sensitivity) }
}

/// A number from swkotor2.ini's `section` (names compared ignoring case).
fn ini_number(game: &std::path::Path, section: &str, key: &str) -> Option<f32> {
    let ini = std::fs::read_to_string(game.join("swkotor2.ini")).ok()?;
    let mut current = String::new();
    for line in ini.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = name.to_string();
        } else if current.eq_ignore_ascii_case(section)
            && let Some((k, value)) = line.split_once('=')
            && k.trim().eq_ignore_ascii_case(key)
        {
            return value.trim().parse::<f32>().ok();
        }
    }
    None
}

/// camerastyle.2da "viewangle" for the area's camera style.
fn camera_fov(res: &mut Resources, style: i32) -> f32 {
    res.table("camerastyle")
        .and_then(|t| t.get(style.max(0) as usize, "viewangle").and_then(|v| v.parse().ok()))
        .unwrap_or(tsl_render::camera::DEFAULT_FOV)
}

/// One model at the origin, lit by a white key light, with an animation.
fn model_scene(res: &mut Resources, name: &str, anim: Option<&str>, time: f32) -> Result<(Scene, Camera), String> {
    let model = res.model(name).ok_or(format!("no model {name}"))?;
    let placed = Placed {
        object: None,
        kind: ObjectKind::Creature,
        model: name.to_string(),
        position: [0.0; 3],
        facing: 0.0,
        head: None,
        head_texture: None,
        texture: None,
        tweak_colour: None,
        animation: None,
        template: name.to_string(),
        weapons: Vec::new(),
        client: None,
    };
    let area = Area {
        sim: None,
        module: String::new(),
        name: name.to_string(),
        layout: Default::default(),
        visibility: None,
        lighting: tsl_render::area::Lighting {
            sun_ambient: [0.4; 3],
            sun_diffuse: [0.8; 3],
            dyn_ambient: [0.3; 3],
            ..Default::default()
        },
        rooms: Vec::new(),
        objects: vec![placed],
        entry: None,
        warnings: Vec::new(),
        head_tracks: Default::default(),
        creature_audio: Default::default(),
    };
    let mut scene = Scene::build(res, &area, time);
    if let Some(anim) = anim
        && let Some(inst) = scene.instances.first_mut()
    {
        inst.animations = vec![anim.to_string()];
    }
    if let Some(inst) = scene.instances.first_mut()
        && inst.animations.is_empty()
    {
        inst.animations = inst.chain.iter().flat_map(|m| m.animations.first()).take(1).map(|a| a.name.clone()).collect();
    }
    scene.update(time);
    let [lo, hi] = model.bounding_box;
    let (lo, hi) = (Vec3::from(lo), Vec3::from(hi));
    let centre = (lo + hi) * 0.5;
    let size = (hi - lo).length().max(1.0);
    let camera = Camera::looking_at(centre + Vec3::new(0.0, size * 1.2, size * 0.3), centre);
    Ok((scene, camera))
}

fn print_info(area: &Area, scene: &Scene, res: &Resources) {
    let l = &area.lighting;
    println!("area {} (module {}): {} rooms, {} objects", area.name, area.module, area.rooms.len(), area.objects.len());
    // Every object tsl-world loaded from the .git, as tsl-sim placed it (the warnings list
    // what it deleted or couldn't place).
    if let Some(sim) = &area.sim {
        let mut kinds: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
        for thing in sim.things() {
            let kind = match thing {
                Thing::Creature(_) => "creatures",
                Thing::Item(_) => "items",
                Thing::Door(_) => "doors",
                Thing::Trigger(_) => "triggers",
                Thing::Encounter(_) => "encounters",
                Thing::Waypoint(_) => "waypoints",
                Thing::Sound(_) => "sounds",
                Thing::Placeable(_) => "placeables",
                Thing::Store(_) => "stores",
                Thing::AreaOfEffect(_) => "areas of effect",
            };
            *kinds.entry(kind).or_default() += 1;
        }
        let listed: Vec<String> = kinds.iter().map(|(k, n)| format!("{n} {k}")).collect();
        println!("simulation: {} ({} warnings)", listed.join(", "), area.warnings.len());
    }
    println!(
        "lighting: sun ambient {:?} diffuse {:?}, dynamic ambient {:?}, fog {} {}..{} {:?}, night {}",
        l.sun_ambient, l.sun_diffuse, l.dyn_ambient, l.sun_fog_on, l.sun_fog_near, l.sun_fog_far, l.sun_fog_colour, l.is_night
    );
    let lightmapped = scene.items.iter().filter(|i| i.material.lightmap.is_some()).count();
    let envmapped = scene.items.iter().filter(|i| i.material.envmap.is_some()).count();
    let skinned = scene.items.iter().filter(|i| i.skin.is_some()).count();
    let animated = scene.instances.iter().filter(|i| !i.animations.is_empty()).count();
    println!(
        "{} meshes ({lightmapped} lightmapped, {envmapped} environment mapped, {skinned} skinned), {} lights, {animated} animated instances",
        scene.items.len(),
        scene.lights.len()
    );
    match (scene.shadow_focus, scene.shadow_light()) {
        (Some(focus), Some(l)) => println!(
            "shadows: {} lit by the light at {:.2},{:.2},{:.2} (radius {}, shadow radius {}), {} caster meshes",
            scene.instances[focus].placed.template, l.position.x, l.position.y, l.position.z, l.radius, l.shadow_radius, scene.shadow_casters.len()
        ),
        (Some(focus), None) => println!("shadows: no shadow-casting light near {}", scene.instances[focus].placed.template),
        _ => println!("shadows: no player"),
    }
    // The player's lights as src/gob_lights.rs picks them (* = the three its parts take).
    for line in scene.light_lines() {
        println!("{line}");
    }
    if area.lighting.wind_power > 0 {
        println!("wind power {}", area.lighting.wind_power);
    }
    if !scene.dangly.is_empty() {
        println!("{} dangly meshes", scene.dangly.len());
    }
    for l in scene.lights.iter().filter(|l| !l.flares.is_empty()) {
        println!("lens flare: {} elements, flare radius {}, at {:.2},{:.2},{:.2}", l.flares.len(), l.flare_radius, l.position.x, l.position.y, l.position.z);
    }
    let alive: usize = scene.emitters.iter().map(|e| e.emitter.particles.len()).sum();
    println!("{} particle emitters, {alive} particles alive", scene.emitters.len());
    for e in &scene.emitters {
        let inst = &scene.instances[e.instance];
        let p = e.emitter.pos;
        println!(
            "  emitter {}:{} {:?} {:?} {:?} at {:.2},{:.2},{:.2}: {} particles",
            inst.placed.model,
            inst.model.nodes[e.node].name,
            e.emitter.def.update,
            e.emitter.def.render,
            e.emitter.def.blend,
            p.x,
            p.y,
            p.z,
            e.emitter.particles.len()
        );
    }
    for inst in scene.instances.iter().filter(|i| i.placed.kind == ObjectKind::Creature && i.animations.is_empty()) {
        let chain: Vec<&str> = inst.chain.iter().map(|m| m.name.as_str()).collect();
        let anims: Vec<&str> = inst.chain.iter().flat_map(|m| m.animations.iter().map(|a| a.name.as_str())).take(12).collect();
        println!("no idle animation: {} ({}), chain {chain:?}, animations {anims:?}", inst.placed.template, inst.placed.model);
    }
    if !res.missing.is_empty() {
        println!("missing: {}", res.missing.join(", "));
    }
}

#[cfg(test)]
mod space_cli_tests {
    use super::*;
    use tsl_sim::phase_d::StarfighterMission as M;

    fn parse(tokens: &[&str]) -> Result<Args, String> {
        parse_args_from(tokens.iter().map(|s| (*s).to_string()))
    }

    #[test]
    fn cli_parses_space_board_space_quest_and_space_mission_flags() {
        let b_default = parse(&["--space-board"]).expect("default --space-board");
        assert_eq!(b_default.space_board, Some(M::TelosExchangeAmbush));

        let b_nar = parse(&["--space-board", "nar", "--board-shot", "forcesight", "--screenshot", "out.png"]).expect("--space-board nar");
        assert_eq!(b_nar.space_board, Some(M::NarShaddaaConvoy));
        assert_eq!(b_nar.board_shot.as_deref(), Some("forcesight"));
        assert_eq!(b_nar.screenshot.as_deref(), Some(std::path::Path::new("out.png")));

        for (flag, expected) in [
            ("telos", M::TelosExchangeAmbush),
            ("onderon", M::OnderonBlockade),
            ("peragus", M::PeragusDebris),
            ("republic", M::RepublicConvoyEscort),
            ("dxun", M::DxunMandalorianRaid),
            ("nar", M::NarShaddaaConvoy),
            ("hutt", M::NalHuttaYachtHeist),
            ("exchange", M::ExchangeShadowFleet),
            ("unknown", M::UnknownRegionsVanguard),
        ] {
            let q = parse(&["--space-quest", flag]).expect("--space-quest");
            assert_eq!(q.space_quest, Some(expected));

            let m = parse(&["--space-mission", flag]).expect("--space-mission");
            assert_eq!(m.starfighter, Some(expected));
        }

        assert!(parse(&["--space-quest", "not_a_mission"]).is_err());

        let q_shot = parse(&["--space-quest", "telos", "--quest-shot", "reaction"]).expect("--quest-shot");
        assert_eq!(q_shot.space_quest, Some(M::TelosExchangeAmbush));
        assert_eq!(q_shot.quest_shot.as_deref(), Some("reaction"));

        let all = parse(&["--space-mission", "all"]).expect("--space-mission all");
        assert!(all.starfighter_gauntlet);
    }

    #[test]
    fn cli_parses_hot_reload_resume_args_matching_default_gameplay_launch() {
        let save_dir = PathBuf::from(r"C:\Users\Jack\AppData\Local\ProjectRedemption\saves\000099 - PR_HOTRELOAD");
        let saves_dir = PathBuf::from(r"C:\Users\Jack\AppData\Local\ProjectRedemption\saves");
        let ctx = tsl_render::hot_reload::ResumeContext {
            game: Some(PathBuf::from(r"C:\KOTOR2")),
            saves_dir: saves_dir.clone(),
            ini: Some(PathBuf::from(r"C:\Users\Jack\AppData\Local\ProjectRedemption\swkotor2.ini")),
            width: 1280,
            height: 720,
            sound: true,
            client: Some("messages".to_string()),
            no_redeemed: false,
            ..tsl_render::hot_reload::ResumeContext::default()
        };
        let full = ctx.full_launch_args(&save_dir, (1920, 1080), Some(false));
        let parsed = parse_args_from(full).expect("parse hot-reload resume args");
        assert_eq!(parsed.save.as_deref(), Some(save_dir.as_path()));
        assert_eq!(parsed.saves.as_deref(), Some(saves_dir.as_path()));
        assert_eq!(parsed.game.as_deref(), Some(std::path::Path::new(r"C:\KOTOR2")));
        assert!(parsed.play);
        assert!(parsed.scripts);
        assert!(parsed.sound);
        assert!(parsed.hot_reload_resume);
        assert_eq!((parsed.width, parsed.height), (1920, 1080));
        assert_eq!(parsed.client, Some(playsim::ClientMode::Messages));
        assert!(!parsed.no_redeemed);
        assert!(parsed.screenshot.is_none());
        assert!(parsed.drive.is_empty());
        assert!(!parsed.save_now);
        assert!(parsed.bench.is_none());
    }
}
