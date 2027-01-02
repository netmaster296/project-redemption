//! A new game in the scene: the player character a character file makes (the
//! BIC the character generation writes, tsl-world's `chargen`), standing at the module's entry
//! point as the server puts it (`tsl_sim::server::Server::new_game`, which the HUD's simulation
//! runs; the viewer's creature is the same file loaded the same way).

use tsl_render::area::Area;
use tsl_render::resources::Resources;

use crate::Spawn;

/// The module a new game starts in: the main menu's New Game checks 001ebo is there
/// and the character generation loads it.
pub const FIRST_MODULE: &str = "001ebo";

/// `--bic FILE`'s player: CSWSPlayer::LoadLocalCharacter over the file (tsl-world's
/// `load_player_character`), at the module's entry point facing its direction, added to the
/// area's objects.
pub fn spawn(res: &mut Resources, area: &mut Area, bic: &[u8]) -> Result<Spawn, String> {
    use tsl_world::gff::Reader;
    let f = tsl_world::gff::File::new(bic).ok_or("the character file isn't a GFF")?;
    let rules = tsl_render::area::world_rules(res);
    let mut ids = tsl_world::ObjectIds::default();
    let top = f.top_level().unwrap_or(0);
    let (mut c, _) = tsl_world::git::load_player_character(&f, top, &mut ids, &res.resman, &tsl_world::NoTalk, &rules).ok_or("the character file's stats didn't load")?;
    let (position, direction) = area.entry.ok_or("the module has no entry point (module.ifo)")?;
    c.object.set_position(position.map(f32::to_bits), false);
    c.object.set_orientation([direction[0], direction[1], 0.0].map(f32::to_bits));
    let before = area.objects.len();
    area.add_creature(res, &c);
    let object = (area.objects.len() > before).then_some(before);
    println!(
        "new game: {} ({} {}, appearance {}, portrait {}) at {:.2},{:.2},{:.2}",
        String::from_utf8_lossy(c.stats.first_name.strings.first().map_or(&b""[..], |s| &s.1[..])),
        if c.stats.gender == 1 { "female" } else { "male" },
        c.stats.rules.slot_class(0),
        c.stats.appearance_type,
        c.object.portrait_id,
        position[0],
        position[1],
        position[2]
    );
    Ok(Spawn { spot: (position, direction), appearance: Some(c.stats.appearance_type as usize), object, creature: Some(c), party: Vec::new() })
}

/// What the menu's process was started with that the game it starts goes on with (the main menu's
/// own `--sound`, `--saves`, `--ini`, `--texture-pack` and `--client`): the menu and the game are one program in
/// the engine, so the game keeps its sound, its saves folder, its ini, its textures and the client that draws it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Passed {
    pub sound: bool,
    pub saves: Option<std::path::PathBuf>,
    pub ini: Option<std::path::PathBuf>,
    pub texture_pack: Option<String>,
    /// The client the menu was asked for (`--client`, else `TSL_CLIENT`; playsim.rs `ClientMode`): the menu has no
    /// server, so it only hands it on to the game it starts, where `--play --scripts` has one.
    pub client: Option<crate::playsim::ClientMode>,
    /// Opt-in Redeemed Combat pack manifest forwarded when Redeemed Combat is toggled ON in Options -> Mods.
    pub redeemed_pack: Option<std::path::PathBuf>,
}

impl Passed {
    /// The arguments, in this order: --sound, --saves DIR (unless `with_saves` is false: the
    /// caller names the folder itself), --ini FILE, --texture-pack NAME, --client match|messages; each only when
    /// the menu had it.
    fn push(&self, out: &mut Vec<std::ffi::OsString>, with_saves: bool) {
        if self.sound {
            out.push("--sound".into());
        }
        if with_saves && let Some(saves) = &self.saves {
            out.push("--saves".into());
            out.push(saves.into());
        }
        if let Some(ini) = &self.ini {
            out.push("--ini".into());
            out.push(ini.into());
        }
        if let Some(pack) = &self.texture_pack {
            out.push("--texture-pack".into());
            out.push(pack.into());
        }
        if let Some(client) = self.client {
            out.push("--client".into());
            out.push(client.name().into());
        }
        if let Some(pack) = &self.redeemed_pack {
            out.push("--redeemed-pack".into());
            out.push(pack.into());
        }
    }
}

/// `--play --scripts --size WxH` and what the menu passes on.
fn tail(out: &mut Vec<std::ffi::OsString>, width: u32, height: u32, passed: &Passed, with_saves: bool) {
    for a in ["--play", "--scripts", "--size"] {
        out.push(a.into());
    }
    out.push(format!("{width}x{height}").into());
    passed.push(out, with_saves);
}

/// The new game's process: `--game GAME --bic FILE --play --scripts --size WxH` and the menu's settings.
pub fn new_game_args(game: &std::path::Path, bic: &std::path::Path, width: u32, height: u32, passed: &Passed) -> Vec<std::ffi::OsString> {
    let mut out: Vec<std::ffi::OsString> = vec!["--game".into(), game.into(), "--bic".into(), bic.into()];
    tail(&mut out, width, height, passed, true);
    out
}

/// The Load Game's process: `--game GAME --save SLOT --saves DIR --play --scripts --size WxH` and the
/// menu's settings (its saves folder is the one the slot was picked from).
pub fn slot_args(game: &std::path::Path, slot: &std::path::Path, saves: &std::path::Path, width: u32, height: u32, passed: &Passed) -> Vec<std::ffi::OsString> {
    let mut out: Vec<std::ffi::OsString> = vec!["--game".into(), game.into(), "--save".into(), slot.into(), "--saves".into(), saves.into()];
    tail(&mut out, width, height, passed, false);
    out
}

/// The developer warp's process: `--game GAME MODULE --play --scripts --size WxH` and the menu's settings.
pub fn module_args(game: &std::path::Path, module: &str, width: u32, height: u32, passed: &Passed) -> Vec<std::ffi::OsString> {
    let mut out: Vec<std::ffi::OsString> = vec!["--game".into(), game.into(), module.into()];
    tail(&mut out, width, height, passed, true);
    out
}

/// The arguments as one line (the log's), redacting any `--coop-password` secret.
pub fn describe(args: &[std::ffi::OsString]) -> String {
    let mut out = Vec::with_capacity(args.len());
    let mut redact_next = false;
    for a in args {
        if redact_next {
            out.push("****".to_string());
            redact_next = false;
        } else {
            let s = a.to_string_lossy().into_owned();
            if s == "--coop-password" {
                redact_next = true;
            }
            out.push(s);
        }
    }
    out.join(" ")
}

/// The exit code of a game's process whose window closed for the main menu (the game over's Main Menu):
/// the game's client main loop then destroys the server and shows the main menu in the same process (DestroyServer
/// DisplayMainMenu(0), CGuiInGame::ShutDown, StartMenuMusic(1, 0x7f, 2)); here the game is a process of its own, so the menu process
/// that waits for it shows the main menu again when it ends with this code (gui.rs `main`).
pub const MAIN_MENU_EXIT: i32 = 3;

/// Builds the in-process CLI argument list for `crate::parse_args_from` from the launcher's
/// `OsString` arguments. When `--redeemed-pack` is absent, appends `--no-redeemed` so disabling
/// Redeemed Combat in Options -> Mods launches 100% pure vanilla even if the parent shell
/// exported `REDEMPTION_REDEEMED_PACK` (without any unsafe environment mutation).
pub(crate) fn in_process_args(args: &[std::ffi::OsString]) -> Vec<String> {
    let mut out: Vec<String> = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if !out.iter().any(|a| a == "--redeemed-pack" || a == "--no-redeemed") {
        out.push("--no-redeemed".to_string());
    }
    out
}

/// Runs a gameplay session in-process on the shared single winit event loop and window (Entry #84),
/// eliminating secondary process/window popouts while preserving full chargen, save/load, and
/// Return-to-Main-Menu handoff. Returns `Ok(true)` when the player exited to the main menu.
fn run(args: Vec<std::ffi::OsString>) -> Result<bool, String> {
    println!("menu: single-window session: redemption {}", describe(&args));
    let cli = in_process_args(&args);
    let parsed = crate::parse_args_from(cli)?;
    // Reset per-session PlaySim overrides (`MODE`, `SEED`, Redeemed/Classic mode flags) so
    // back-to-back in-process sessions start cleanly with their own CLI/Options state.
    crate::playsim::reset_session_overrides();
    // Release the menu's UI-only audio device so gameplay can install its shared area mixer
    // cleanly on the same process; `ui_audio::uninstall()` is idempotent.
    crate::ui_audio::uninstall();
    tsl_render::window::reset_left_to_menu();
    let res = crate::run(parsed);
    crate::ui_audio::uninstall();
    let code = if tsl_render::window::left_to_menu() { MAIN_MENU_EXIT } else { 0 };
    tsl_render::window::reset_left_to_menu();
    res?;
    let to_menu = ended_for_menu(Some(code))
        .map_err(|_| format!("in-process game session ended with unexpected code {code}"))?;
    if to_menu {
        println!("menu: single-window session ended for the main menu: showing the main menu again");
    } else {
        tsl_render::winit_loop::close_window();
    }
    Ok(to_menu)
}

/// A game's exit code read by the menu process: 0 the game was left (its window closed), `MAIN_MENU_EXIT` the main menu again, any
/// other an error.
fn ended_for_menu(code: Option<i32>) -> Result<bool, ()> {
    match code {
        Some(0) => Ok(false),
        Some(MAIN_MENU_EXIT) => Ok(true),
        _ => Err(()),
    }
}

#[cfg(test)]
mod main_menu_exit_tests {
    /// The game over's Main Menu brings the menu process's main menu back; a closed window ends it; anything else is an error.
    #[test]
    fn the_menu_comes_back_only_for_the_main_menu_code() {
        assert_eq!(super::ended_for_menu(Some(super::MAIN_MENU_EXIT)), Ok(true));
        assert_eq!(super::ended_for_menu(Some(0)), Ok(false));
        assert_eq!(super::ended_for_menu(Some(1)), Err(()));
        assert_eq!(super::ended_for_menu(None), Err(()));
    }
}

/// From the new game's window: the game started with the character file (redemption --bic FILE
/// --play --scripts, the module 001ebo), in a process of its own (winit allows one event loop
/// per process). Waits for it.
pub fn start(game: &std::path::Path, bic: &std::path::Path, width: u32, height: u32, passed: &Passed) -> Result<bool, String> {
    println!("new game: starting {} with {}", FIRST_MODULE, bic.display());
    run(new_game_args(game, bic, width, height, passed))
}

/// From the main menu's Load Game: the slot picked, the game started from it (redemption --save
/// SLOT --saves DIR --play --scripts) in a process of its own, as start does for a new game.
pub fn start_slot(game: &std::path::Path, slot: &std::path::Path, saves: &std::path::Path, width: u32, height: u32, passed: &Passed) -> Result<bool, String> {
    println!("load game: starting {}", slot.display());
    run(slot_args(game, slot, saves, width, height, passed))
}

/// From the developer module list or the Load Module debug menu: the module picked, started (redemption MODULE --play
/// --scripts) in a process of its own, as start does for a new game.
pub fn start_module(game: &std::path::Path, module: &str, width: u32, height: u32, passed: &Passed) -> Result<bool, String> {
    println!("developer warp: starting {module}");
    run(module_args(game, module, width, height, passed))
}

/// A process started with arguments the caller made (the co-op host's: `slot_args` and `coop_host_args`).
pub fn run_args(args: Vec<std::ffi::OsString>) -> Result<bool, String> {
    run(args)
}

/// What a co-op host's game gets on top of the New Game / Load Game arguments.
pub fn coop_host_args(cfg: &crate::coop::HostConfig, name: &str) -> Vec<std::ffi::OsString> {
    let mut out: Vec<std::ffi::OsString> = vec![
        "--coop-host".into(),
        cfg.port.to_string().into(),
        "--coop-name".into(),
        name.into(),
        "--coop-max-players".into(),
        cfg.max_players.to_string().into(),
    ];
    if !cfg.lobby_name.trim().is_empty() {
        out.push("--coop-lobby".into());
        out.push(cfg.lobby_name.trim().into());
    }
    if !cfg.password.is_empty() {
        out.push("--coop-password".into());
        out.push(cfg.password.clone().into());
    }
    if !cfg.hotjoin {
        out.push("--coop-no-hotjoin".into());
    }
    if !cfg.public_lobby {
        out.push("--coop-lan-only".into());
    }
    if !cfg.upnp {
        out.push("--coop-no-upnp".into());
    }
    if !cfg.directory_url.trim().is_empty() {
        out.push("--coop-directory".into());
        out.push(cfg.directory_url.trim().into());
    }
    out
}

/// A co-op guest's game: the host's game (`save`, downloaded by the menu; without it the game downloads it
/// itself) played from the guest's own saves folder, `--coop-join ADDRESS`, plus optional `--coop-bic` and `--coop-password`.
#[allow(clippy::too_many_arguments)]
pub fn coop_guest_args(
    game: &std::path::Path,
    address: &str,
    name: &str,
    password: &str,
    save: Option<&std::path::Path>,
    bic: Option<&std::path::Path>,
    width: u32,
    height: u32,
    passed: &Passed,
) -> Vec<std::ffi::OsString> {
    let mut out: Vec<std::ffi::OsString> = vec!["--game".into(), game.into()];
    if let Some(save) = save {
        out.push("--save".into());
        out.push(save.into());
    }
    out.push("--saves".into());
    out.push(crate::coop::guest_saves_dir().into());
    tail(&mut out, width, height, passed, false);
    out.extend(["--coop-join".into(), address.into(), "--coop-name".into(), name.into()]);
    if !password.is_empty() {
        out.push("--coop-password".into());
        out.push(password.into());
    }
    if let Some(bic) = bic {
        out.push("--coop-bic".into());
        out.push(bic.into());
    }
    out
}

/// From the Co-op screen's Join: starts the guest's game, rejoining when it exits with
/// `coop::REJOIN_EXIT` (the host changed areas). Subprocess isolation is intentionally kept
/// strictly for co-op guests because `coop.rs` still terminates guest sessions via
/// `std::process::exit(code)` on host area travel / disconnect; isolating it prevents hard-exiting
/// the main menu app while solo New Game, Load Game, Module Warp, and Co-op Host run in-process.
#[allow(clippy::too_many_arguments)]
pub fn start_coop_guest(
    game: &std::path::Path,
    address: &str,
    name: &str,
    password: &str,
    save: Option<&std::path::Path>,
    bic: Option<&std::path::Path>,
    width: u32,
    height: u32,
    passed: &Passed,
) -> Result<bool, String> {
    let mut save = save.map(std::path::Path::to_path_buf);
    let mut attempt: usize = 0;
    loop {
        attempt += 1;
        let args = coop_guest_args(game, address, name, password, save.as_deref(), bic, width, height, passed);
        println!("co-op: joining {address} (attempt {attempt})");
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        println!("menu: the guest's process: redemption {}", describe(&args));
        let mut cmd = std::process::Command::new(exe);
        cmd.args(&args);
        if !args.iter().any(|a| a == "--redeemed-pack") {
            cmd.env_remove("REDEMPTION_REDEEMED_PACK");
        }
        let status = cmd.status().map_err(|e| e.to_string())?;
        match status.code() {
            Some(c) if c == crate::coop::REJOIN_EXIT => {
                println!("co-op: the host changed areas; rejoining");
                std::thread::sleep(std::time::Duration::from_secs(4));
                save = None;
            }
            Some(0) => return Ok(false),
            Some(MAIN_MENU_EXIT) => return Ok(true),
            _ => {
                println!("co-op: the guest's game ended with {status}");
                return Ok(true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn strings(v: Vec<std::ffi::OsString>) -> Vec<String> {
        v.into_iter().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    /// The three processes the main menu starts: the menu's --sound, --saves, --ini and texture
    /// pack go on to the game, each only when the menu had it, after the start's own arguments.
    #[test]
    fn the_menus_processes_take_its_settings_along() {
        let (game, bic, slot, saves) = (Path::new("G"), Path::new("p.bic"), Path::new("S/000004 - Game3"), Path::new("S"));
        let none = Passed::default();
        assert_eq!(strings(new_game_args(game, bic, 1280, 720, &none)), ["--game", "G", "--bic", "p.bic", "--play", "--scripts", "--size", "1280x720"]);
        assert_eq!(strings(slot_args(game, slot, saves, 800, 600, &none)), ["--game", "G", "--save", "S/000004 - Game3", "--saves", "S", "--play", "--scripts", "--size", "800x600"]);
        assert_eq!(strings(module_args(game, "203tel", 1280, 720, &none)), ["--game", "G", "203tel", "--play", "--scripts", "--size", "1280x720"]);
        let all = Passed { sound: true, saves: Some("T/saves".into()), ini: Some("T/k.ini".into()), texture_pack: Some("swpc_tex_tpb".into()), client: Some(crate::playsim::ClientMode::Messages), redeemed_pack: None };
        let rest = ["--sound", "--saves", "T/saves", "--ini", "T/k.ini", "--texture-pack", "swpc_tex_tpb", "--client", "messages"];
        let mut want: Vec<&str> = vec!["--game", "G", "--bic", "p.bic", "--play", "--scripts", "--size", "1280x720"];
        want.extend(rest);
        assert_eq!(strings(new_game_args(game, bic, 1280, 720, &all)), want);
        let mut want: Vec<&str> = vec!["--game", "G", "203tel", "--play", "--scripts", "--size", "1280x720"];
        want.extend(rest);
        assert_eq!(strings(module_args(game, "203tel", 1280, 720, &all)), want);
        // Load Game names the folder it picked the slot from: the menu's --saves isn't given twice.
        assert_eq!(
            strings(slot_args(game, slot, saves, 1280, 720, &all)),
            ["--game", "G", "--save", "S/000004 - Game3", "--saves", "S", "--play", "--scripts", "--size", "1280x720", "--sound", "--ini", "T/k.ini", "--texture-pack", "swpc_tex_tpb", "--client", "messages"]
        );
        // The client asked for goes on as asked, match too.
        let matched = Passed { client: Some(crate::playsim::ClientMode::Match), ..Passed::default() };
        assert_eq!(strings(slot_args(game, slot, saves, 1280, 720, &matched))[10..], ["--client", "match"]);
        let sound_only = Passed { sound: true, ..Passed::default() };
        assert_eq!(strings(new_game_args(game, bic, 1280, 720, &sound_only)).last().map(String::as_str), Some("--sound"));
        let with_pack = Passed { redeemed_pack: Some("pack/redeemed_anim.toml".into()), ..Passed::default() };
        assert_eq!(strings(new_game_args(game, bic, 1280, 720, &with_pack))[8..], ["--redeemed-pack", "pack/redeemed_anim.toml"]);
    }

    #[test]
    fn single_window_in_process_args_parse_cleanly_for_new_game_load_and_coop() {
        let (game, bic, slot, saves) = (Path::new("G"), Path::new("p.bic"), Path::new("S/000004 - Game3"), Path::new("S"));
        // Without --redeemed-pack, in_process_args injects --no-redeemed so vanilla stays strict.
        let vanilla = in_process_args(&new_game_args(game, bic, 1280, 720, &Passed::default()));
        assert!(vanilla.iter().any(|a| a == "--no-redeemed"));
        let parsed = crate::parse_args_from(vanilla).expect("parse vanilla new game");
        assert!(parsed.play && parsed.scripts && parsed.no_redeemed);
        assert_eq!(parsed.bic.as_deref(), Some(Path::new("p.bic")));
        assert_eq!(parsed.module.as_deref(), Some(FIRST_MODULE));
        assert_eq!((parsed.width, parsed.height), (1280, 720));

        // With --redeemed-pack, in_process_args preserves it without injecting --no-redeemed.
        let with_pack = Passed { redeemed_pack: Some("pack/redeemed_anim.toml".into()), ..Passed::default() };
        let modded = in_process_args(&slot_args(game, slot, saves, 1920, 1080, &with_pack));
        assert!(!modded.iter().any(|a| a == "--no-redeemed"));
        let parsed_mod = crate::parse_args_from(modded).expect("parse modded slot load");
        assert!(!parsed_mod.no_redeemed);
        assert_eq!(parsed_mod.redeemed_pack.as_deref(), Some(Path::new("pack/redeemed_anim.toml")));
        assert_eq!(parsed_mod.save.as_deref(), Some(slot));

        // Co-op guest args also parse cleanly for single-window in-process execution.
        let guest = in_process_args(&coop_guest_args(
            game,
            "127.0.0.1:7777",
            "Atton",
            "pw",
            Some(slot),
            Some(bic),
            1280,
            720,
            &Passed::default(),
        ));
        let parsed_guest = crate::parse_args_from(guest).expect("parse coop guest");
        assert_eq!(parsed_guest.coop_join.as_deref(), Some("127.0.0.1:7777"));
        assert_eq!(parsed_guest.coop_name.as_deref(), Some("Atton"));
        assert_eq!(parsed_guest.coop_bic.as_deref(), Some(bic));
    }
}
