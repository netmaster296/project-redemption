//! A standalone renderer for KOTOR II content: area layouts, room models with their
//! lightmaps, placeables, doors and skinned creatures with their idle animation, shaded the
//! way the engine's vertex and fragment programs shade them. maps the
//! original renderer this follows; `redemption` (src/main.rs) is the viewer.

pub mod anim;
pub mod malachor_bridge;
pub mod anim_runtime;
pub mod planetary_lighting;
pub mod sun_shadow;
pub mod texture_upgrade;
pub mod env_overhaul;
pub mod weapon_overhaul;
pub mod nar_shaddaa;
pub mod nar_shaddaa_env;
pub mod peragus_atmosphere;
pub mod hivemind_ai;
pub mod jedi_support_ai;
pub mod peragus_hazards;
pub mod telos_ascent_skybox;
pub mod dxun_onderon_env;
pub mod dantooine_korriban_env;
pub mod malachor_emperor_env;
pub mod restoration_shields;
pub mod polar_academy;
pub mod swoop_driveby;
pub mod player_speeder;
pub mod force_wheel;
pub mod combo_hitbox_preview;
pub mod gui_combo_builder;
pub mod damage_numbers;
pub mod faction_reputation;
pub mod gui_factions;
pub mod gui_combat_ledger;
pub mod telos_base_deathtrap;
pub mod telos_tank_boss;
pub use crate::creature_ai::telos_merc_ai;
pub use crate::gpu::telos_surface;
pub use crate::weather::polar_snow;
pub mod phase_d_arcade;
pub mod citadel_flight;
pub mod gui_ship_selector;
pub mod space_boarding;
pub mod space_combat;
pub mod space_models;
pub mod space_quests;
pub mod space_voice;
pub mod telos_tank_golem_narrative;
pub mod redeemed_glb;
pub mod app_flow;
pub mod menu_music;
pub mod appearance;
pub mod animbase;
pub mod animbase_objects;
pub mod animbase_rest;
pub mod area;
pub mod aur_camera;
pub mod aur_camera_draw;
pub mod aur_math;
pub mod behaviors;
pub mod camera;
pub mod cast_visual;
pub mod census;
pub mod client_anim;
pub mod client_area;
pub mod combat_fx;
pub mod control;
pub mod rk4;
pub mod creature_motion;
pub mod creature_equip;
pub mod creature_events;
pub mod creature_loop;
pub mod creature_combat;
pub mod creature_state;
pub mod creature_step;
pub mod creature_ai;
pub mod creature_model;
pub mod combat_scene;
pub mod footstep_fx;
pub mod material_anim;
pub mod key_readers;
pub mod bump;
pub mod render_states;
pub mod arb_dispatch;
pub mod part_draw;
pub mod fragment_view;
pub mod minimap;
pub mod action_lists;
pub mod target_lists;
pub mod hud_rules;
pub mod indicators;
pub mod tooltip;
pub mod movie_play;
pub mod movie_window;
pub mod focus;
pub mod hud_names;
pub mod hud_ctor;
pub mod hud_input;
pub mod hud_update;
pub mod hud_callbacks;
pub use tsl_gui::action_queue;
pub mod hud_target_name;
pub mod hud_entries;
pub mod target_menu;
pub mod hud_builders;
pub mod hud_entry_calls;
pub mod sight;
pub mod party_control;
pub mod control_follow;
pub mod render_client;
pub mod client_update;
pub mod client_appearance;
pub mod server_peek;
pub mod client_doors;
pub mod creature_sound;
pub mod dangly;
pub mod camera_anim;
pub mod camera_dialog_ctl;
pub mod dialog_camera;
pub mod dialog_flow;
pub mod dialog_look;
pub mod dialog_orient;
pub mod dialog_panels;
pub mod dialog_update;
pub mod ingame_dialog;
pub mod ingame_gui;
pub mod ingame_object;
pub mod journal_screen;
pub mod ingame_dialog_anim;
pub mod ingame_dialog_scene;
pub mod tlk_tokens;
pub mod diff;
pub mod dress;
pub mod effects;
pub mod fb_effects;
pub mod feedback;
pub mod floaty;
pub mod flares;
pub mod follow;
pub mod follow_collision;
pub mod follow_module;
pub mod follow_state;
pub mod gob;
pub mod gob_lights;
pub mod perf_telemetry;
pub mod gob_material;
pub mod head_turn;
pub mod minigame_host;
pub mod minigame_input;
pub mod client_object;
pub mod client_item;
pub mod client_object_more;
pub mod client_item_more;
pub mod flow_chart;
pub mod flow_screens;
pub mod skill_entry;
pub mod abilities_text;
pub mod lights_check;
pub mod gobhits;
pub mod hit_check;
pub mod hot_reload;
pub mod input;
pub mod client_input;
pub mod event_table;
pub mod exo_ini;
pub mod client_dialog_timing;
pub mod exo_backend;
pub mod options_save;
pub mod options_setters;
pub mod workbench_flow;
pub mod render_options;
pub mod soft_shadows;
pub mod soft_shadows_gpu;
pub mod fb_setup;
pub mod fb_init;
pub mod beam_state;
pub mod process_input;
pub mod camera_free;
pub mod camera_death;
pub mod camera_navigate;
pub mod camera_view;
pub mod glow;
pub mod gpu;
pub mod grass;
pub mod gui_controls;
pub mod journal_client;
pub mod motion;
pub mod motion_scene;
pub mod overlay;
pub mod particles;
pub mod proc_tex;
pub mod passive_look;
pub mod pick;
pub mod player;
pub mod step_scene;
pub mod ai_scene;
pub mod projectile;
pub mod resources;
pub mod scene;
pub mod scene_hits;
pub mod room_gob;
pub mod scene_frame;
pub mod scene_record;
pub mod scene_rooms;
pub mod saber;
pub mod scene_state;
pub mod projections;
pub mod shadows;
pub mod skin;
pub mod skin_blur;
pub mod skin_vp;
pub mod snapshot;
pub mod gob_geom;
pub mod model_seams;
pub mod sound_calls;
pub mod static_mat;
pub mod tweak;
pub mod vfx;
pub mod vfx_point;
pub mod vfx_ranges;
pub mod vfx_dispatch;
pub mod vfx_object;
pub mod vfx_projectiles;
pub mod uv_anim;
pub mod walk;
pub mod weather;
pub mod wind;
pub mod window;
pub mod winit_loop;

use std::fs;
use std::path::{Path, PathBuf};

const STEAM_APP_MANIFEST: &str = "appmanifest_208580.acf";
const GAME_FOLDER: &str = "Knights of the Old Republic II";

/// Default read-only GOG/Retail/Steam candidate suffixes checked across drives on Windows.
const WINDOWS_REL_CANDIDATES: &[&str] = &[
    r"Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
    r"Program Files\Steam\steamapps\common\Knights of the Old Republic II",
    r"Steam\steamapps\common\Knights of the Old Republic II",
    r"SteamLibrary\steamapps\common\Knights of the Old Republic II",
    r"Games\SteamLibrary\steamapps\common\Knights of the Old Republic II",
    r"Games\Steam\steamapps\common\Knights of the Old Republic II",
    r"GOG Games\Star Wars - KotOR2",
    r"GOG Games\Star Wars - Knights of the Old Republic II",
    r"Program Files (x86)\GOG Galaxy\Games\Star Wars - KotOR2",
    r"Program Files\GOG Galaxy\Games\Star Wars - KotOR2",
    r"GOG Galaxy\Games\Star Wars - KotOR2",
    r"Games\Star Wars - KotOR2",
    r"Games\Knights of the Old Republic II",
    r"Program Files (x86)\LucasArts\SWKotOR2",
    r"LucasArts\SWKotOR2",
    r"SWKotOR2",
];

/// Returns `true` when `dir` looks like a readable compatible game data installation (checks `chitin.key` only).
pub fn has_game_data(dir: &Path) -> bool {
    if dir.as_os_str().is_empty() {
        return false;
    }
    fs::File::open(dir.join("chitin.key")).is_ok()
        || fs::File::open(dir.join("CHITIN.KEY")).is_ok()
}

/// Per-user file that remembers a manually chosen KOTOR II installation folder across launches.
pub fn saved_game_dir_path() -> PathBuf {
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA")
        && !local.is_empty()
    {
        return PathBuf::from(local).join("ProjectRedemption").join("game_dir.txt");
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("project-redemption").join("game_dir.txt");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home).join(".config").join("project-redemption").join("game_dir.txt");
    }
    std::env::temp_dir().join("project-redemption-game-dir.txt")
}

/// Persists a verified KOTOR II install directory outside the game folder so future launches find it automatically.
pub fn save_game_dir(dir: &Path) {
    let path = saved_game_dir_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, dir.to_string_lossy().as_bytes());
}

fn load_saved_game_dir() -> Option<PathBuf> {
    let text = fs::read_to_string(saved_game_dir_path()).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let dir = PathBuf::from(trimmed);
    has_game_data(&dir).then_some(dir)
}

#[cfg(windows)]
fn query_windows_registry_value(key: &str, value: &str) -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("reg")
        .args(["query", key, "/v", value])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    for line in stdout.lines() {
        if let Some(idx) = line.find("REG_SZ") {
            let val = line[idx + "REG_SZ".len()..].trim();
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
        if let Some(idx) = line.find("REG_EXPAND_SZ") {
            let val = line[idx + "REG_EXPAND_SZ".len()..].trim();
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

fn steam_install_from_root(steam_root: &Path) -> Option<PathBuf> {
    let direct = steam_root.join("steamapps").join("common").join(GAME_FOLDER);
    if has_game_data(&direct) {
        return Some(direct);
    }
    let vdf = steam_root.join("steamapps").join("libraryfolders.vdf");
    let libraries = fs::read_to_string(vdf).ok()?;
    libraries
        .lines()
        .filter_map(|line| line.trim().strip_prefix("\"path\""))
        .map(|value| PathBuf::from(value.trim().trim_matches('"').replace(r"\\", r"\")))
        .find(|library| {
            library.join("steamapps").join(STEAM_APP_MANIFEST).is_file()
                || has_game_data(&library.join("steamapps").join("common").join(GAME_FOLDER))
        })
        .map(|library| library.join("steamapps").join("common").join(GAME_FOLDER))
        .filter(|dir| has_game_data(dir))
}

/// Discovers a read-only compatible game data folder in Steam libraries (data files only).
/// Checks fast local filesystem paths first (< 1 ms) and only queries the Windows Registry
/// if Steam is installed in a non-standard directory.
pub fn steam_install() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        for root in [
            r"C:\Program Files (x86)\Steam",
            r"C:\Program Files\Steam",
            r"D:\Steam",
            r"E:\Steam",
            r"C:\Steam",
        ] {
            if let Some(found) = steam_install_from_root(Path::new(root)) {
                return Some(found);
            }
        }
        for (key, val) in [
            (r"HKCU\Software\Valve\Steam", "SteamPath"),
            (r"HKLM\SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"),
            (r"HKLM\SOFTWARE\Valve\Steam", "InstallPath"),
        ] {
            if let Some(p) = query_windows_registry_value(key, val)
                && let Some(found) = steam_install_from_root(Path::new(&p.replace('/', r"\")))
            {
                return Some(found);
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            let h = PathBuf::from(home);
            for rel in [
                ".local/share/Steam",
                ".steam/steam",
                ".var/app/com.valvesoftware.Steam/.local/share/Steam",
                "Library/Application Support/Steam",
            ] {
                if let Some(found) = steam_install_from_root(&h.join(rel)) {
                    return Some(found);
                }
            }
        }
    }
    None
}

/// Discovers a read-only compatible game data folder in GOG, Retail, or multi-drive locations (data files only).
pub fn gog_install() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        for drive in ['C', 'D', 'E', 'F', 'G', 'H'] {
            let root = PathBuf::from(format!(r"{drive}:\"));
            if !root.is_dir() {
                continue;
            }
            for rel in WINDOWS_REL_CANDIDATES {
                let cand = root.join(rel);
                if has_game_data(&cand) {
                    return Some(cand);
                }
            }
        }
        for (key, val) in [
            (r"HKLM\SOFTWARE\WOW6432Node\GOG.com\Games\1421404581", "path"),
            (r"HKLM\SOFTWARE\GOG.com\Games\1421404581", "path"),
            (r"HKLM\SOFTWARE\WOW6432Node\LucasArts\KotOR2", "Path"),
            (r"HKLM\SOFTWARE\LucasArts\KotOR2", "Path"),
        ] {
            if let Some(p) = query_windows_registry_value(key, val) {
                let dir = PathBuf::from(p);
                if has_game_data(&dir) {
                    return Some(dir);
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            let h = PathBuf::from(home);
            for rel in [
                "GOG Games/Star Wars - KotOR2/game",
                "GOG Games/Star Wars - KotOR2",
                "Games/Star Wars - KotOR2",
            ] {
                let cand = h.join(rel);
                if has_game_data(&cand) {
                    return Some(cand);
                }
            }
        }
    }
    None
}

/// Discovers the read-only `pack/` directory across `tsl_resman::overlays()`, executable
/// ancestors, current working directory, workspace manifest root, or `%LOCALAPPDATA%/ProjectRedemption/pack`.
/// Returns the first directory containing `lighting/planetary_lighting.toml`, `env_models.toml`,
/// or `redeemed_anim.toml`.
pub fn discover_pack_dir() -> Option<PathBuf> {
    fn has_env_or_lighting_pack(dir: &Path) -> bool {
        dir.join("lighting").join("planetary_lighting.toml").is_file()
            || dir.join("env_models.toml").is_file()
    }

    fn find_with<F: Fn(&Path) -> bool>(pred: F) -> Option<PathBuf> {
        for overlay in tsl_resman::overlays() {
            let sub = overlay.join("pack");
            if pred(&sub) {
                return Some(sub);
            }
            if pred(&overlay) {
                return Some(overlay);
            }
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(exe_dir) = exe.parent()
        {
            for rel in ["pack", "../pack", "../../pack", "../../../pack"] {
                let cand = exe_dir.join(rel);
                if pred(&cand) {
                    return Some(cand);
                }
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            let cand = cwd.join("pack");
            if pred(&cand) {
                return Some(cand);
            }
        }
        let manifest_pack = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("pack");
        if pred(&manifest_pack) {
            return Some(manifest_pack);
        }
        #[cfg(windows)]
        if let Ok(local) = std::env::var("LOCALAPPDATA")
            && !local.is_empty()
        {
            let cand = PathBuf::from(local).join("ProjectRedemption").join("pack");
            if pred(&cand) {
                return Some(cand);
            }
        }
        #[cfg(not(windows))]
        {
            if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
                && !xdg.is_empty()
            {
                let cand = PathBuf::from(xdg).join("ProjectRedemption").join("pack");
                if pred(&cand) {
                    return Some(cand);
                }
            }
            if let Ok(home) = std::env::var("HOME")
                && !home.is_empty()
            {
                let cand = PathBuf::from(home).join(".local").join("share").join("ProjectRedemption").join("pack");
                if pred(&cand) {
                    return Some(cand);
                }
            }
        }
        None
    }

    // Prefer full environment/lighting packs before falling back to legacy redeemed_anim-only folders
    // (e.g. older copies next to the binary or in %LOCALAPPDATA%).
    find_with(has_env_or_lighting_pack).or_else(|| find_with(|dir| dir.join("redeemed_anim.toml").is_file()))
}

/// Discovers a read-only compatible game data folder from `REDEMPTION_GAME_DIR`, `TSL_GAME_DIR`,
/// previously saved user selection, executable/current directory, Steam libraries, or GOG/Retail
/// install directories across local drives (checks `chitin.key` only).
pub fn discover_install() -> Option<PathBuf> {
    for var in ["REDEMPTION_GAME_DIR", "TSL_GAME_DIR"] {
        if let Some(dir) = std::env::var_os(var)
            && !dir.is_empty()
        {
            return Some(PathBuf::from(dir));
        }
    }
    if let Some(saved) = load_saved_game_dir() {
        return Some(saved);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
        && has_game_data(exe_dir)
    {
        return Some(exe_dir.to_path_buf());
    }
    if let Ok(cwd) = std::env::current_dir()
        && has_game_data(&cwd)
    {
        return Some(cwd);
    }
    steam_install().or_else(gog_install)
}

/// Opens a native folder picker on Windows when KOTOR II isn't found in standard Steam/GOG paths,
/// validates `chitin.key` (also checking one parent up if the user clicked `Modules`/`Override`),
/// and saves the valid path to `game_dir.txt` so subsequent launches boot automatically.
#[cfg(windows)]
pub fn pick_install_interactive() -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let ps = r#"
Add-Type -AssemblyName System.Windows.Forms
$dlg = New-Object System.Windows.Forms.FolderBrowserDialog
$dlg.Description = 'Select your Star Wars: Knights of the Old Republic II install folder (containing chitin.key)'
$dlg.ShowNewFolderButton = $false
if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
    Write-Output $dlg.SelectedPath
}
"#;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", ps])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if chosen.is_empty() {
        return None;
    }
    let path = PathBuf::from(chosen);
    let resolved = if has_game_data(&path) {
        Some(path)
    } else if let Some(parent) = path.parent()
        && has_game_data(parent)
    {
        Some(parent.to_path_buf())
    } else {
        None
    };
    if let Some(ref valid) = resolved {
        save_game_dir(valid);
    }
    resolved
}

#[cfg(not(windows))]
pub fn pick_install_interactive() -> Option<PathBuf> {
    None
}

/// Shows a native Windows error popup (`MessageBoxW`) when a double-clicked GUI launch fails so
/// the console window never silently disappears without telling the player what happened.
#[cfg(windows)]
pub fn show_error_dialog(title: &str, message: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: *mut core::ffi::c_void, text: *const u16, caption: *const u16, utype: u32) -> i32;
    }
    const MB_OK: u32 = 0x0000_0000;
    const MB_ICONERROR: u32 = 0x0000_0010;
    let mut t: Vec<u16> = title.encode_utf16().collect();
    t.push(0);
    let mut m: Vec<u16> = message.encode_utf16().collect();
    m.push(0);
    // SAFETY: Valid null-terminated UTF-16 buffers passed to Win32 MessageBoxW.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), m.as_ptr(), t.as_ptr(), MB_OK | MB_ICONERROR);
    }
}

#[cfg(not(windows))]
pub fn show_error_dialog(_title: &str, _message: &str) {}

/// Shows a native Windows Yes/No confirmation popup (`MessageBoxW`) and returns `true` when the
/// user clicks **Yes**. On non-Windows platforms returns `false`.
#[cfg(windows)]
pub fn show_confirm_dialog(title: &str, message: &str) -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: *mut core::ffi::c_void, text: *const u16, caption: *const u16, utype: u32) -> i32;
    }
    const MB_YESNO: u32 = 0x0000_0004;
    const MB_ICONINFORMATION: u32 = 0x0000_0040;
    const MB_SETFOREGROUND: u32 = 0x0001_0000;
    const IDYES: i32 = 6;
    let mut t: Vec<u16> = title.encode_utf16().collect();
    t.push(0);
    let mut m: Vec<u16> = message.encode_utf16().collect();
    m.push(0);
    // SAFETY: Valid null-terminated UTF-16 buffers passed to Win32 MessageBoxW.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), m.as_ptr(), t.as_ptr(), MB_YESNO | MB_ICONINFORMATION | MB_SETFOREGROUND) == IDYES
    }
}

#[cfg(not(windows))]
pub fn show_confirm_dialog(_title: &str, _message: &str) -> bool {
    false
}
pub mod object_anim;
pub mod placeable_client;
pub mod door_client;
pub mod trigger_client;
pub mod trap_fx;
pub mod world_objects;
pub mod gui_areatrans;
pub mod gui_colours;
pub mod pazaak_display;
pub mod pazaak_ctor;
pub mod pazaak_card;
/// The save and load screen's small functions, standalone over tsl-net's WorldHost (cli-gui-saveload-sheet-stats).
pub mod saveload_flow;
/// the game's load path (the Load button, the autosave load, the staging, the entries' constructors, the quick load)
/// standalone over tsl-net's WorldHost (cli-anim-saveload-quickload-3).
pub mod load_flow;
pub mod gui_maphider;
pub mod dialog_window;
pub mod aoe_client;
pub mod object_base;
pub mod gamepad;
pub mod gamepad_text;
pub mod gamepad_help;
pub mod gamepad_menu;
pub mod inventory_list;
pub mod menu_bar;
pub mod menu_ctor;
pub mod messages_ctor;
pub mod messages_screen;
pub mod chargen_events;
pub mod chargen_panels;
pub mod main_menu_events;
pub mod message_box;
pub mod debug_menus;
#[cfg(test)]
mod client_input_script;
