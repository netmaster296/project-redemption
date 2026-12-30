//! The main menu's Co-op button (between Load Game and Movies) and its three native KOTOR II screens:
//!
//! 1. [`CoopScreen`]: hub with **Server Browser**, **Host a New Game**, **Host from Save**,
//!    **Lobby Settings**, **Guest Character**, and **Your Name**.
//! 2. [`LobbySettingsScreen`]: configure **Lobby Name**, optional **Password**, **Hotjoin**
//!    (Enabled/Locked), **Listing** (Public + LAN / LAN Only), **UPnP Forward** (On/Off), and
//!    **Directory URL** (plus **Paste Directory URL**), persisted to `%LOCALAPPDATA%\ProjectRedemption\coop\coop.ini`.
//! 3. [`ServerBrowserScreen`]: scrollable live list of discovered `[LAN]` (UDP 5122) and `[NET]`
//!    (public master directory) lobbies showing area, players, `[OPEN]`/`[LOCK]`, hotjoin status,
//!    and mod compatibility, plus **Join Selected**, **Password**, **Direct IP**, **Paste IP**,
//!    and **Refresh**.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{control, navigable};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res};
use winit::keyboard::KeyCode;

use crate::coop::{self, Downloaded, HostConfig, Prefs};
use crate::coop_net::{BrowserScanner, DiscoveredLobby, LobbySource};
use crate::gui::ResHost;
use crate::gui_menu::{self, Act, EV_BACK, Panel, Rows, TextBox};
use crate::gui_options::{Kind, OCtx, OptScreen, clear_highlight, hint};

/// What the Co-op screens asked `gui.rs` to launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Open Character Creation for the host, then launch a new game hosting with `config`.
    HostNew { config: HostConfig, name: String },
    /// Pick an existing save to host from with `config`.
    HostSave { config: HostConfig, name: String },
    /// Open Character Creation to create or replace the guest's own co-op character (`guest.bic`),
    /// then return to the Co-op screen.
    CreateGuestCharacter,
    /// Play the host's game (downloaded into `save`). When `needs_character` is true (host has no
    /// free companion yet and guest has no saved `guest.bic`), `gui.rs` opens Character Creation
    /// first and then launches straight into the host's game.
    Join {
        address: String,
        name: String,
        password: String,
        save: PathBuf,
        bic: Option<PathBuf>,
        needs_character: bool,
    },
}

thread_local! {
    static ACTION: RefCell<Option<Action>> = const { RefCell::new(None) };
    static GAME: RefCell<PathBuf> = const { RefCell::new(PathBuf::new()) };
}

/// The game folder the screen's download & browser check files against (`gui.rs` sets it).
pub fn set_game(game: &std::path::Path) {
    GAME.with(|g| *g.borrow_mut() = game.to_path_buf());
}

pub fn take_action() -> Option<Action> {
    ACTION.with(|a| a.borrow_mut().take())
}

fn has_action() -> bool {
    ACTION.with(|a| a.borrow().is_some())
}

fn set_action(a: Action) {
    ACTION.with(|s| *s.borrow_mut() = Some(a));
}

// --- the main menu's button -------------------------------------------------------------------------

/// The main menu's Co-op button: a copy of Load Game's, put where Movies was, with Movies, Music,
/// Options and Quit moved down one place. Returns its control.
pub fn add_main_menu_button(w: &mut MemWorld<ResHost>, panel: u32, controls: &mut crate::gui::Controls) -> Res<Option<u32>> {
    let find = |controls: &crate::gui::Controls, tag: &str| controls.iter().find(|c| c.0 == tag).map(|c| c.2);
    let (Some(load), Some(movies)) = (find(controls, "BTN_LOADGAME"), find(controls, "BTN_MOVIES")) else { return Ok(None) };
    let l_ext = gui_menu::extent_of(w, load + control::EXTENT)?;
    let m_ext = gui_menu::extent_of(w, movies + control::EXTENT)?;
    let pitch = (m_ext[1] - l_ext[1]).max(l_ext[3] + 2);
    let mut below: Vec<(u32, [i32; 4])> = Vec::new();
    for tag in ["BTN_MOVIES", "BTN_MUSIC", "BTN_OPTIONS", "BTN_EXIT"] {
        if let Some(c) = find(controls, tag) {
            below.push((c, gui_menu::extent_of(w, c + control::EXTENT)?));
        }
    }
    for &(c, e) in &below {
        let at = gui_menu::put_extent(w, [e[0], e[1] + pitch, e[2], e[3]])?;
        w.vcall(c, gui_menu::V_SET_EXTENT, &[at])?;
        w.reset_scratch();
    }
    let coop = w.new_control(Class::Button)?;
    let at = gui_menu::put_extent(w, m_ext)?;
    w.vcall(coop, gui_menu::V_INITIALIZE_LIKE, &[at, load, 1f32.to_bits()])?;
    gui_menu::set_text_at(w, gui_menu::text_params(Class::Button, coop), b"Co-op")?;
    w.tcall(gui_menu::F_PANEL_ADD_CONTROL, panel, &[coop])?;
    w.w32(load + navigable::DOWN, coop)?;
    w.w32(coop + navigable::UP, load)?;
    w.w32(coop + navigable::DOWN, movies)?;
    w.w32(movies + navigable::UP, coop)?;
    w.w32(coop + navigable::LEFT, 0)?;
    w.w32(coop + navigable::RIGHT, 0)?;
    w.reset_scratch();
    controls.push(("BTN_COOP".to_string(), Class::Button, coop));
    Ok(Some(coop))
}

// --- shared keyboard typing & clipboard helpers -----------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextMode {
    /// Host address (`192.168.1.2:5121`, hostnames — no spaces).
    Address,
    /// Display name / lobby name (allows spaces, auto-capitalizes first letter).
    Name,
    /// Secret password (no spaces, allows digits/letters/punctuation).
    Password,
    /// HTTP/HTTPS directory URL (`http://...`, `https://...` — allows `:`, `/`, `.`, `-`, `_`).
    Url,
}

/// The character a key types into a field (shift isn't read by the GUI key path: `;` types `:` for
/// addresses/URLs; `/` types `/`).
fn key_char(key: KeyCode, mode: TextMode) -> Option<char> {
    use KeyCode::*;
    let c = match key {
        Digit0 | Numpad0 => '0',
        Digit1 | Numpad1 => '1',
        Digit2 | Numpad2 => '2',
        Digit3 | Numpad3 => '3',
        Digit4 | Numpad4 => '4',
        Digit5 | Numpad5 => '5',
        Digit6 | Numpad6 => '6',
        Digit7 | Numpad7 => '7',
        Digit8 | Numpad8 => '8',
        Digit9 | Numpad9 => '9',
        Period | NumpadDecimal => '.',
        Minus | NumpadSubtract => '-',
        Semicolon => ':',
        Slash | NumpadDivide if matches!(mode, TextMode::Url | TextMode::Password) => '/',
        Space if mode == TextMode::Name => ' ',
        KeyA => 'a',
        KeyB => 'b',
        KeyC => 'c',
        KeyD => 'd',
        KeyE => 'e',
        KeyF => 'f',
        KeyG => 'g',
        KeyH => 'h',
        KeyI => 'i',
        KeyJ => 'j',
        KeyK => 'k',
        KeyL => 'l',
        KeyM => 'm',
        KeyN => 'n',
        KeyO => 'o',
        KeyP => 'p',
        KeyQ => 'q',
        KeyR => 'r',
        KeyS => 's',
        KeyT => 't',
        KeyU => 'u',
        KeyV => 'v',
        KeyW => 'w',
        KeyX => 'x',
        KeyY => 'y',
        KeyZ => 'z',
        _ => return None,
    };
    Some(c)
}

fn edit_text(text: &mut String, key: KeyCode, mode: TextMode, max_len: usize) -> bool {
    match key {
        KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Escape | KeyCode::Tab => return false,
        KeyCode::Backspace => {
            text.pop();
        }
        KeyCode::Delete => text.clear(),
        k => {
            if let Some(ch) = key_char(k, mode)
                && text.chars().count() < max_len
            {
                if mode == TextMode::Name && text.is_empty() {
                    text.extend(ch.to_uppercase());
                } else {
                    text.push(ch);
                }
            }
        }
    }
    true
}

fn mask_pw(pw: &str) -> String {
    if pw.is_empty() {
        String::new()
    } else {
        "*".repeat(pw.chars().count().min(12))
    }
}

/// The clipboard's text (PowerShell's Get-Clipboard on Windows: no clipboard crate in the engine).
#[cfg(windows)]
fn clipboard_text() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", "Get-Clipboard -Raw"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(not(windows))]
fn clipboard_text() -> Option<String> {
    None
}

/// Clones `extra_tags` vertically beneath `last_tag` in an `optionsmain_p` panel using the exact
/// row pitch between `prev_tag` and `last_tag`.
fn clone_section_buttons(w: &mut MemWorld<ResHost>, p: &mut Panel, prev_tag: &str, last_tag: &str, extra_tags: &[&str]) -> Res<()> {
    let (Some(btn_prev), Some(btn_last)) = (p.get(prev_tag), p.get(last_tag)) else { return Ok(()) };
    let e_prev = gui_menu::extent_of(w, btn_prev + control::EXTENT)?;
    let e_last = gui_menu::extent_of(w, btn_last + control::EXTENT)?;
    let pitch = (e_last[1] - e_prev[1]).max(e_last[3] + 4);
    let mut prev = btn_last;
    for (idx, &tag) in extra_tags.iter().enumerate() {
        let ext = [e_last[0], e_last[1] + pitch * (idx as i32 + 1), e_last[2], e_last[3]];
        let btn = w.new_control(Class::Button)?;
        let ext_at = gui_menu::put_extent(w, ext)?;
        w.vcall(btn, gui_menu::V_INITIALIZE_LIKE, &[ext_at, btn_last, 1f32.to_bits()])?;
        w.tcall(gui_menu::F_PANEL_ADD_CONTROL, p.panel, &[btn])?;
        w.w32(prev + navigable::DOWN, btn)?;
        w.w32(btn + navigable::UP, prev)?;
        w.w32(btn + navigable::DOWN, 0)?;
        w.w32(btn + navigable::LEFT, 0)?;
        w.w32(btn + navigable::RIGHT, 0)?;
        w.reset_scratch();
        p.controls.push((tag.to_string(), Class::Button, btn));
        prev = btn;
    }
    Ok(())
}

fn enable_pulse(w: &mut MemWorld<ResHost>, p: &Panel, tags: &[&str]) -> Res<()> {
    for &tag in tags {
        if let Some(c) = p.get(tag) {
            w.w32(c + control::CUSTOM, 0)?;
            w.tcall(gui_menu::F_BORDER_SET_PULSING, c + tsl_gui::obj::button::HILIGHT + tsl_gui::obj::border::PARAMS, &[1, 1, 0])?;
            w.reset_scratch();
        }
    }
    Ok(())
}

// ===================================================================================================
// Screen 1: CoopScreen (Main Menu -> Co-op hub)
// ===================================================================================================

const COOP_RENAMES: [(&str, &str); 5] = [
    ("BTN_GAMEPLAY", "BTN_BROWSER"),
    ("BTN_FEEDBACK", "BTN_HOST_NEW"),
    ("BTN_AUTOPAUSE", "BTN_HOST"),
    ("BTN_GRAPHICS", "BTN_LOBBY_CFG"),
    ("BTN_SOUND", "BTN_GUEST_CHAR"),
];

const COOP_BUTTONS: [&str; 6] = [
    "BTN_BROWSER",
    "BTN_HOST_NEW",
    "BTN_HOST",
    "BTN_LOBBY_CFG",
    "BTN_GUEST_CHAR",
    "BTN_NAME",
];

pub struct CoopScreen {
    p: Panel,
    desc: TextBox,
    prefs: Prefs,
    editing_name: bool,
    close: bool,
    addresses: Vec<String>,
    guest_char_name: Option<String>,
}

impl CoopScreen {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<CoopScreen> {
        let loads: Vec<(&str, u32)> = [
            "LBL_TITLE",
            "LB_DESC",
            "BTN_GAMEPLAY",
            "BTN_FEEDBACK",
            "BTN_AUTOPAUSE",
            "BTN_GRAPHICS",
            "BTN_SOUND",
            "BTN_BACK",
            "LBL_BAR1",
            "LBL_BAR2",
            "LBL_BAR3",
        ]
        .iter()
        .map(|t| (*t, 1))
        .collect();
        let mut p = gui_menu::build(w, "optionsmain_p", &loads)?;
        for c in &mut p.controls {
            if let Some((_, to)) = COOP_RENAMES.iter().find(|(from, _)| *from == c.0) {
                c.0 = to.to_string();
            }
        }
        clone_section_buttons(w, &mut p, "BTN_LOBBY_CFG", "BTN_GUEST_CHAR", &["BTN_NAME"])?;
        enable_pulse(w, &p, &COOP_BUTTONS)?;
        gui_menu::set_text(w, &p, "LBL_TITLE", b"Co-op")?;
        let desc = TextBox::new(w, p.get("LB_DESC").unwrap_or(0))?;
        if let Some(c) = p.get("BTN_BROWSER") {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, p.panel, &[c, 0])?;
            w.reset_scratch();
        }
        let mut prefs = Prefs::load();
        if prefs.name.trim().is_empty() {
            prefs.name = coop::default_name();
        }
        let guest_char_name = coop::guest_character_name(&coop::guest_bic_path());
        Ok(CoopScreen {
            p,
            desc,
            prefs,
            editing_name: false,
            close: false,
            addresses: Vec::new(),
            guest_char_name,
        })
    }

    fn labels(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let caret = if self.editing_name { "_" } else { "" };
        let guest_char = match &self.guest_char_name {
            Some(name) => format!("Guest Character: {name}"),
            None => "Guest Character: Create".to_string(),
        };
        let lock_badge = if self.prefs.host_password.is_empty() { "Open" } else { "Locked" };
        let hj_badge = if self.prefs.hotjoin { "Hotjoin" } else { "Closed" };
        let lines = [
            ("BTN_BROWSER", "Server Browser".to_string()),
            ("BTN_HOST_NEW", "Host a New Game".to_string()),
            ("BTN_HOST", "Host from Save".to_string()),
            ("BTN_LOBBY_CFG", format!("Lobby Settings ({lock_badge}, {hj_badge})")),
            ("BTN_GUEST_CHAR", guest_char),
            ("BTN_NAME", format!("Your Name: {}{caret}", self.prefs.name)),
        ];
        for (tag, text) in lines {
            gui_menu::set_text(w, &self.p, tag, text.as_bytes())?;
        }
        Ok(())
    }

    fn describe(&mut self, w: &mut MemWorld<ResHost>, tag: &str) -> Res<()> {
        let cfg = self.prefs.host_config();
        let port = cfg.port;
        if matches!(tag, "BTN_HOST_NEW" | "BTN_HOST") && self.addresses.is_empty() {
            self.addresses = coop::local_addresses();
        }
        let host_ips = || {
            if self.addresses.is_empty() {
                format!("your IP address, port {port}")
            } else {
                self.addresses.iter().map(|a| format!("{a}:{port}")).collect::<Vec<_>>().join(" or ")
            }
        };
        let text = match tag {
            "BTN_BROWSER" => "Server Browser: find and join live co-op games automatically on LAN / Radmin VPN and via the public master lobby directory, or direct-join by IP address. Supports password-protected lobbies and hotjoin into live games.".to_string(),
            "BTN_HOST_NEW" => {
                let here = host_ips();
                let pw = if cfg.password.is_empty() { "Open" } else { "Password-protected" };
                let hj = if cfg.hotjoin { "Hotjoin ON" } else { "Hotjoin LOCKED" };
                format!(
                    "Host a New Game (\"{}\", {pw}, {hj}): create your character and start a brand-new co-op campaign. Friends discover you automatically in the Server Browser or join directly at {here}. Press F8 in-game to toggle Hotjoin anytime.",
                    cfg.lobby_name
                )
            }
            "BTN_HOST" => {
                let here = host_ips();
                let pw = if cfg.password.is_empty() { "Open" } else { "Password-protected" };
                let hj = if cfg.hotjoin { "Hotjoin ON" } else { "Hotjoin LOCKED" };
                format!(
                    "Host from Save (\"{}\", {pw}, {hj}): load any save and host co-op with live hotjoin. Friends with a matching install can drop in mid-session via the Server Browser or {here}. Press F8 in-game to toggle Hotjoin.",
                    cfg.lobby_name
                )
            }
            "BTN_LOBBY_CFG" => {
                let pw = if cfg.password.is_empty() { "Open (no password)" } else { "Password set" };
                let listing = if cfg.public_lobby && !cfg.directory_url.is_empty() {
                    format!("Public + LAN ({})", cfg.directory_url)
                } else if cfg.public_lobby {
                    "LAN + VPN auto-discovery (set Directory URL for public internet listing)".to_string()
                } else {
                    "LAN / VPN only".to_string()
                };
                format!(
                    "Lobby Settings: customize your Lobby Name (\"{}\"), Password ({pw}), Hotjoin ({}), Listing ({listing}), and UPnP auto port-forwarding ({}).",
                    cfg.lobby_name,
                    if cfg.hotjoin { "Enabled" } else { "Locked" },
                    if cfg.upnp { "On" } else { "Off" }
                )
            }
            "BTN_GUEST_CHAR" => match &self.guest_char_name {
                Some(name) => format!("Guest Character ({name}): click to open Character Creation and build a new custom co-op character. Used automatically whenever you join a solo host or new game until companions join."),
                None => "Guest Character: open Character Creation to build your custom co-op character in advance. Used automatically when joining a solo host or new game until companions join.".to_string(),
            },
            "BTN_NAME" => "Your Name: shown to the host and in the lobby list. Click, type, then press Enter.".to_string(),
            "BTN_BACK" => "Return to the main menu.".to_string(),
            _ => return Ok(()),
        };
        self.desc.set(w, text.as_bytes())
    }
}

impl OptScreen for CoopScreen {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        self.guest_char_name = coop::guest_character_name(&coop::guest_bic_path());
        self.labels(w)?;
        self.describe(w, "BTN_BROWSER")?;
        cx.log.push(format!("coop menu up (name {:?}, port {})", self.prefs.name, self.prefs.port));
        Ok(())
    }

    fn resumed(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx) -> Res<()> {
        // Reload preferences edited in Lobby Settings or Server Browser; if the browser queued a
        // Join action, immediately close this hub so gui.rs launches into the game/CharGen.
        self.prefs = Prefs::load();
        if self.prefs.name.trim().is_empty() {
            self.prefs.name = coop::default_name();
        }
        self.guest_char_name = coop::guest_character_name(&coop::guest_bic_path());
        if has_action() {
            self.close = true;
            return Ok(());
        }
        self.labels(w)?;
        self.describe(w, "BTN_BROWSER")
    }

    fn input(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut OCtx, event: u32) -> Res<Act> {
        if self.editing_name {
            return Ok(Act::Done);
        }
        match event {
            EV_BACK | 0x2e => Ok(Act::Close),
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, c: u32) -> Res<Act> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        if self.editing_name {
            self.editing_name = false;
            let _ = self.prefs.save();
        }
        match tag.as_str() {
            "BTN_BACK" => {
                let _ = self.prefs.save();
                return Ok(Act::Close);
            }
            "BTN_BROWSER" => {
                let _ = self.prefs.save();
                return Ok(Act::Options(Kind::CoopBrowser));
            }
            "BTN_LOBBY_CFG" => {
                let _ = self.prefs.save();
                return Ok(Act::Options(Kind::CoopLobby));
            }
            "BTN_HOST_NEW" => {
                let _ = self.prefs.save();
                let config = self.prefs.host_config();
                cx.log.push(format!("coop menu: host new game \"{}\" on port {}", config.lobby_name, config.port));
                set_action(Action::HostNew { config, name: self.prefs.name.clone() });
                return Ok(Act::Close);
            }
            "BTN_HOST" => {
                let _ = self.prefs.save();
                let config = self.prefs.host_config();
                cx.log.push(format!("coop menu: host from save \"{}\" on port {}", config.lobby_name, config.port));
                set_action(Action::HostSave { config, name: self.prefs.name.clone() });
                return Ok(Act::Close);
            }
            "BTN_GUEST_CHAR" => {
                let _ = self.prefs.save();
                cx.log.push("coop menu: open Character Creation for guest character".into());
                set_action(Action::CreateGuestCharacter);
                return Ok(Act::Close);
            }
            "BTN_NAME" => {
                self.editing_name = true;
                self.prefs.name.clear();
                self.labels(w)?;
                self.describe(w, "BTN_NAME")?;
            }
            _ => {}
        }
        Ok(Act::Done)
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx, c: u32) -> Res<()> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        self.describe(w, &tag)
    }

    fn text_key(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx, key: KeyCode) -> Res<bool> {
        if !self.editing_name {
            return Ok(false);
        }
        if !edit_text(&mut self.prefs.name, key, TextMode::Name, 40) {
            self.editing_name = false;
            let _ = self.prefs.save();
        }
        self.labels(w)?;
        Ok(true)
    }

    fn wants_close(&self) -> bool {
        self.close
    }
}

// ===================================================================================================
// Screen 2: LobbySettingsScreen (Co-op -> Lobby Settings)
// ===================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LobbyField {
    LobbyName,
    HostPassword,
    DirectoryUrl,
}

const LOBBY_RENAMES: [(&str, &str); 5] = [
    ("BTN_GAMEPLAY", "BTN_LOBBY_NAME"),
    ("BTN_FEEDBACK", "BTN_HOST_PW"),
    ("BTN_AUTOPAUSE", "BTN_HOTJOIN"),
    ("BTN_GRAPHICS", "BTN_PUBLIC"),
    ("BTN_SOUND", "BTN_UPNP"),
];

const LOBBY_BUTTONS: [&str; 7] = [
    "BTN_LOBBY_NAME",
    "BTN_HOST_PW",
    "BTN_HOTJOIN",
    "BTN_PUBLIC",
    "BTN_UPNP",
    "BTN_DIR_URL",
    "BTN_PASTE_DIR",
];

pub struct LobbySettingsScreen {
    p: Panel,
    desc: TextBox,
    prefs: Prefs,
    editing: Option<LobbyField>,
}

impl LobbySettingsScreen {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<LobbySettingsScreen> {
        let loads: Vec<(&str, u32)> = [
            "LBL_TITLE",
            "LB_DESC",
            "BTN_GAMEPLAY",
            "BTN_FEEDBACK",
            "BTN_AUTOPAUSE",
            "BTN_GRAPHICS",
            "BTN_SOUND",
            "BTN_BACK",
            "LBL_BAR1",
            "LBL_BAR2",
            "LBL_BAR3",
        ]
        .iter()
        .map(|t| (*t, 1))
        .collect();
        let mut p = gui_menu::build(w, "optionsmain_p", &loads)?;
        for c in &mut p.controls {
            if let Some((_, to)) = LOBBY_RENAMES.iter().find(|(from, _)| *from == c.0) {
                c.0 = to.to_string();
            }
        }
        clone_section_buttons(w, &mut p, "BTN_PUBLIC", "BTN_UPNP", &["BTN_DIR_URL", "BTN_PASTE_DIR"])?;
        enable_pulse(w, &p, &LOBBY_BUTTONS)?;
        gui_menu::set_text(w, &p, "LBL_TITLE", b"Lobby Settings")?;
        let desc = TextBox::new(w, p.get("LB_DESC").unwrap_or(0))?;
        if let Some(c) = p.get("BTN_LOBBY_NAME") {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, p.panel, &[c, 0])?;
            w.reset_scratch();
        }
        let prefs = Prefs::load();
        Ok(LobbySettingsScreen { p, desc, prefs, editing: None })
    }

    fn labels(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let caret = |f: LobbyField| if self.editing == Some(f) { "_" } else { "" };
        let lobby = if self.prefs.lobby_name.is_empty() && self.editing != Some(LobbyField::LobbyName) {
            "(auto)".to_string()
        } else {
            self.prefs.lobby_name.clone()
        };
        let pw = if self.editing == Some(LobbyField::HostPassword) {
            format!("{}_", mask_pw(&self.prefs.host_password))
        } else if self.prefs.host_password.is_empty() {
            "Open (none)".to_string()
        } else {
            format!("{} (Locked)", mask_pw(&self.prefs.host_password))
        };
        let dir_short = if self.prefs.directory_url.is_empty() && self.editing != Some(LobbyField::DirectoryUrl) {
            "(LAN only)".to_string()
        } else {
            let s = self.prefs.directory_url.trim_start_matches("https://").trim_start_matches("http://");
            let mut short: String = s.chars().take(20).collect();
            if s.chars().count() > 20 {
                short.push_str("..");
            }
            format!("{short}{}", caret(LobbyField::DirectoryUrl))
        };
        let lines = [
            ("BTN_LOBBY_NAME", format!("Lobby Name: {lobby}{}", caret(LobbyField::LobbyName))),
            ("BTN_HOST_PW", format!("Password: {pw}")),
            ("BTN_HOTJOIN", format!("Hotjoin: {}", if self.prefs.hotjoin { "Enabled" } else { "Locked" })),
            ("BTN_PUBLIC", format!("Listing: {}", if self.prefs.public_lobby { "Public + LAN" } else { "LAN Only" })),
            ("BTN_UPNP", format!("UPnP Forward: {}", if self.prefs.upnp { "On" } else { "Off" })),
            ("BTN_DIR_URL", format!("Directory: {dir_short}")),
            ("BTN_PASTE_DIR", "Paste Directory URL".to_string()),
        ];
        for (tag, text) in lines {
            gui_menu::set_text(w, &self.p, tag, text.as_bytes())?;
        }
        Ok(())
    }

    fn describe(&mut self, w: &mut MemWorld<ResHost>, tag: &str) -> Res<()> {
        let text = match tag {
            "BTN_LOBBY_NAME" => "Lobby Name: shown to players in the Server Browser. Click, type, and press Enter (leave blank to default to '<Your Name>'s Game').".to_string(),
            "BTN_HOST_PW" => "Lobby Password: optional secret required to join your session. Never broadcast in lobby listings (verified via SHA-256 hash). Click and type to set; press Delete to make the lobby Open.".to_string(),
            "BTN_HOTJOIN" => "Hotjoin: when Enabled, friends can join your live game mid-session at any time (downloading your live save automatically). You can also press F8 in-game to lock or reopen hotjoin live.".to_string(),
            "BTN_PUBLIC" => "Listing: 'Public + LAN' announces your lobby on your local LAN/VPN AND to your configured Public Master Directory server. 'LAN Only' keeps it visible only on your local network / Radmin VPN.".to_string(),
            "BTN_UPNP" => format!("UPnP Auto-Forward: automatically asks your home router to forward TCP port {} while hosting so friends over the internet can connect without manual router setup. Behind CGNAT (Starlink/cellular/campus Wi-Fi) or UPnP off? Forward TCP {} manually or use LAN/VPN (Tailscale/Radmin).", self.prefs.port, self.prefs.port),
            "BTN_DIR_URL" => {
                let cur = if self.prefs.directory_url.is_empty() { "(none — LAN/VPN discovery only)" } else { &self.prefs.directory_url };
                format!("Master Lobby Directory URL: {cur}. Enter an http:// or https:// URL of a redemption-lobby server or Cloudflare Worker, or click Paste Directory URL below.")
            }
            "BTN_PASTE_DIR" => "Paste a Master Lobby Directory URL (e.g. https://your-lobby.workers.dev or http://host:5123) from the clipboard.".to_string(),
            "BTN_BACK" => "Save Lobby Settings and return to the Co-op menu.".to_string(),
            _ => return Ok(()),
        };
        self.desc.set(w, text.as_bytes())
    }
}

impl OptScreen for LobbySettingsScreen {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        self.labels(w)?;
        self.describe(w, "BTN_LOBBY_NAME")?;
        cx.log.push("coop lobby settings up".into());
        Ok(())
    }

    fn input(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut OCtx, event: u32) -> Res<Act> {
        if self.editing.is_some() {
            return Ok(Act::Done);
        }
        match event {
            EV_BACK | 0x2e => {
                let _ = self.prefs.save();
                Ok(Act::Close)
            }
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx, c: u32) -> Res<Act> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        if self.editing.is_some() {
            self.editing = None;
            let _ = self.prefs.save();
        }
        match tag.as_str() {
            "BTN_BACK" => {
                let _ = self.prefs.save();
                return Ok(Act::Close);
            }
            "BTN_LOBBY_NAME" => {
                self.editing = Some(LobbyField::LobbyName);
                self.labels(w)?;
                self.describe(w, "BTN_LOBBY_NAME")?;
            }
            "BTN_HOST_PW" => {
                self.editing = Some(LobbyField::HostPassword);
                self.prefs.host_password.clear();
                self.labels(w)?;
                self.describe(w, "BTN_HOST_PW")?;
            }
            "BTN_HOTJOIN" => {
                self.prefs.hotjoin = !self.prefs.hotjoin;
                let _ = self.prefs.save();
                self.labels(w)?;
                self.describe(w, "BTN_HOTJOIN")?;
            }
            "BTN_PUBLIC" => {
                self.prefs.public_lobby = !self.prefs.public_lobby;
                let _ = self.prefs.save();
                self.labels(w)?;
                self.describe(w, "BTN_PUBLIC")?;
            }
            "BTN_UPNP" => {
                self.prefs.upnp = !self.prefs.upnp;
                let _ = self.prefs.save();
                self.labels(w)?;
                self.describe(w, "BTN_UPNP")?;
            }
            "BTN_DIR_URL" => {
                self.editing = Some(LobbyField::DirectoryUrl);
                self.labels(w)?;
                self.describe(w, "BTN_DIR_URL")?;
            }
            "BTN_PASTE_DIR" => match clipboard_text() {
                Some(t) if !t.trim().is_empty() => {
                    self.prefs.directory_url = t.trim().chars().filter(|c| !c.is_whitespace()).take(160).collect();
                    let _ = self.prefs.save();
                    self.labels(w)?;
                    let msg = format!("Directory URL set to: {}", self.prefs.directory_url);
                    self.desc.set(w, msg.as_bytes())?;
                }
                _ => self.desc.set(w, b"The clipboard has no text.")?,
            },
            _ => {}
        }
        Ok(Act::Done)
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx, c: u32) -> Res<()> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        self.describe(w, &tag)
    }

    fn text_key(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx, key: KeyCode) -> Res<bool> {
        let Some(field) = self.editing else { return Ok(false) };
        let keep = match field {
            LobbyField::LobbyName => edit_text(&mut self.prefs.lobby_name, key, TextMode::Name, 48),
            LobbyField::HostPassword => edit_text(&mut self.prefs.host_password, key, TextMode::Password, 48),
            LobbyField::DirectoryUrl => edit_text(&mut self.prefs.directory_url, key, TextMode::Url, 160),
        };
        if !keep {
            self.editing = None;
            let _ = self.prefs.save();
        }
        self.labels(w)?;
        Ok(true)
    }
}

// ===================================================================================================
// Screen 3: ServerBrowserScreen (Co-op -> Server Browser)
// ===================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BrowserField {
    Password,
    DirectAddress,
}

struct Joining {
    progress: Arc<Mutex<String>>,
    result: Arc<Mutex<Option<Result<Downloaded, String>>>>,
    address: String,
    password: String,
}

pub struct ServerBrowserScreen {
    p: Panel,
    rows: Rows,
    desc: TextBox,
    prefs: Prefs,
    local_fp: u64,
    scanner: BrowserScanner,
    lobbies: Vec<DiscoveredLobby>,
    selected: Option<usize>,
    online_status: String,
    join_password: String,
    editing: Option<BrowserField>,
    joining: Option<Joining>,
    shown_progress: String,
    close: bool,
    last_rows_sig: Vec<String>,
}

impl ServerBrowserScreen {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<ServerBrowserScreen> {
        let loads: Vec<(&str, u32)> = [
            "LB_OPTIONS",
            "LBL_TITLE",
            "LB_DESC",
            "BTN_BACK",
            "BTN_DEFAULT",
            "LBL_BAR1",
            "LBL_BAR2",
            "LBL_BAR3",
        ]
        .iter()
        .map(|t| (*t, 1))
        .collect();
        let mut p = crate::gui_optcheck::build(w, "optfeedback_p", &loads)?;
        if let Some(c) = p.get("BTN_DEFAULT") {
            crate::gui_optcheck::fit_default(w, c)?;
        }
        hint(w, &p, "BTN_BACK", 0x62)?;
        hint(w, &p, "BTN_DEFAULT", 0x79)?;
        clear_highlight(w, &p, &["BTN_DEFAULT", "BTN_BACK"])?;
        gui_menu::set_text(w, &p, "LBL_TITLE", b"Server Browser")?;
        gui_menu::set_text(w, &p, "BTN_DEFAULT", b"Refresh")?;

        // Shrink LB_DESC cleanly from the bottom to make room for 4 native action buttons directly
        // beneath it (Join Selected, Password, Direct IP, Paste IP) with zero overlap.
        let desc_id = p.get("LB_DESC").unwrap_or(0);
        let proto_btn = p.get("BTN_DEFAULT").or_else(|| p.get("BTN_BACK")).unwrap_or(0);
        if desc_id != 0 && proto_btn != 0 {
            let d_ext = gui_menu::extent_of(w, desc_id + control::EXTENT)?;
            let b_ext = gui_menu::extent_of(w, proto_btn + control::EXTENT)?;
            let bh = b_ext[3].clamp(24, 34);
            let gap = 5i32;
            let pitch = bh + gap;
            let total_btns_h = pitch * 4;
            let new_dh = (d_ext[3] - total_btns_h - 6).max(80);
            let new_desc_ext = gui_menu::put_extent(w, [d_ext[0], d_ext[1], d_ext[2], new_dh])?;
            w.vcall(desc_id, gui_menu::V_SET_EXTENT, &[new_desc_ext])?;
            w.reset_scratch();

            let start_y = d_ext[1] + new_dh + 8;
            let mut prev = 0u32;
            for (idx, tag) in ["BTN_JOIN_SEL", "BTN_JOIN_PW", "BTN_DIRECT_IP", "BTN_PASTE_IP"].iter().enumerate() {
                let ext = [d_ext[0], start_y + pitch * idx as i32, d_ext[2], bh];
                let btn = w.new_control(Class::Button)?;
                let at = gui_menu::put_extent(w, ext)?;
                w.vcall(btn, gui_menu::V_INITIALIZE_LIKE, &[at, proto_btn, 1f32.to_bits()])?;
                w.tcall(gui_menu::F_PANEL_ADD_CONTROL, p.panel, &[btn])?;
                if prev != 0 {
                    w.w32(prev + navigable::DOWN, btn)?;
                    w.w32(btn + navigable::UP, prev)?;
                }
                w.w32(btn + navigable::DOWN, 0)?;
                w.w32(btn + navigable::LEFT, 0)?;
                w.w32(btn + navigable::RIGHT, 0)?;
                w.reset_scratch();
                p.controls.push(((*tag).to_string(), Class::Button, btn));
                prev = btn;
            }
            enable_pulse(w, &p, &["BTN_JOIN_SEL", "BTN_JOIN_PW", "BTN_DIRECT_IP", "BTN_PASTE_IP"])?;
        }

        let desc = TextBox::new(w, desc_id)?;
        let list = p.get("LB_OPTIONS").unwrap_or(0);
        let rows = Rows::new(w, list, Class::Button, 0);
        if list != 0 {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, p.panel, &[list, 0])?;
            w.reset_scratch();
        }

        let mut prefs = Prefs::load();
        if prefs.name.trim().is_empty() {
            prefs.name = coop::default_name();
        }
        let game = GAME.with(|g| g.borrow().clone());
        let local_fp = if game.as_os_str().is_empty() { 0 } else { coop::fingerprint(&game) };
        let scanner = BrowserScanner::start(prefs.directory_url.clone());

        Ok(ServerBrowserScreen {
            p,
            rows,
            desc,
            prefs,
            local_fp,
            scanner,
            lobbies: Vec::new(),
            selected: None,
            online_status: "Scanning LAN and directory...".into(),
            join_password: String::new(),
            editing: None,
            joining: None,
            shown_progress: String::new(),
            close: false,
            last_rows_sig: Vec::new(),
        })
    }

    fn labels(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let caret = |f: BrowserField| if self.editing == Some(f) { "_" } else { "" };
        let join_label = if self.joining.is_some() {
            "Joining...".to_string()
        } else if self.selected.is_some_and(|i| i < self.lobbies.len()) {
            "Join Selected Lobby".to_string()
        } else {
            "Join Direct IP".to_string()
        };
        let pw_text = if self.editing == Some(BrowserField::Password) {
            format!("{}_", mask_pw(&self.join_password))
        } else if self.join_password.is_empty() {
            "(none)".to_string()
        } else {
            mask_pw(&self.join_password)
        };
        let ip_text = if self.prefs.address.is_empty() && self.editing != Some(BrowserField::DirectAddress) {
            "(click to type)".to_string()
        } else {
            format!("{}{}", self.prefs.address, caret(BrowserField::DirectAddress))
        };
        for (tag, text) in [
            ("BTN_JOIN_SEL", join_label),
            ("BTN_JOIN_PW", format!("Password: {pw_text}")),
            ("BTN_DIRECT_IP", format!("Direct IP: {ip_text}")),
            ("BTN_PASTE_IP", "Paste IP".to_string()),
        ] {
            gui_menu::set_text(w, &self.p, tag, text.as_bytes())?;
        }
        Ok(())
    }

    fn sync_lobbies(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let snap = self.scanner.snapshot();
        let status_changed = snap.online_status != self.online_status;
        self.online_status = snap.online_status;

        let new_rows: Vec<String> = if snap.lobbies.is_empty() {
            vec!["(No live lobbies found — click Refresh or use Direct IP)".to_string()]
        } else {
            snap.lobbies.iter().map(|l| l.list_row(self.local_fp)).collect()
        };
        if new_rows != self.last_rows_sig || status_changed {
            // Preserve selection by lobby_id across refreshes.
            let prev_id = self.selected.and_then(|i| self.lobbies.get(i)).map(|l| l.lobby_id);
            self.lobbies = snap.lobbies;
            self.selected = prev_id
                .and_then(|id| self.lobbies.iter().position(|l| l.lobby_id == id))
                .or_else(|| (!self.lobbies.is_empty()).then_some(0));
            if new_rows != self.last_rows_sig {
                self.last_rows_sig = new_rows.clone();
                let bytes: Vec<Vec<u8>> = new_rows.into_iter().map(String::into_bytes).collect();
                self.rows.set(w, &bytes)?;
                if let Some(sel) = self.selected {
                    gui_menu::select(w, self.rows.list, sel as i32)?;
                }
            }
            self.labels(w)?;
            if self.joining.is_none() {
                self.show_selected_details(w)?;
            }
        }
        Ok(())
    }

    fn show_selected_details(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if self.joining.is_some() {
            let text = self.shown_progress.clone();
            return self.desc.set(w, text.as_bytes());
        }
        let text = if let Some(l) = self.selected.and_then(|i| self.lobbies.get(i)) {
            let src = match l.source {
                LobbySource::Lan => "LAN / VPN",
                LobbySource::Online => "Public Online",
            };
            let compat = if l.protocol != tsl_session::coop::PROTOCOL {
                format!("VERSION MISMATCH (host protocol {}, yours {})", l.protocol, tsl_session::coop::PROTOCOL)
            } else if !l.compatible(self.local_fp) {
                "MOD/FILE MISMATCH (same KOTOR II version & mods required)".to_string()
            } else {
                "Mods & version match".to_string()
            };
            format!(
                "{} (Host: {}) | Area: {} | Players: {}/{} | {} | Hotjoin: {} | Source: {} ({}) | {} | {}",
                l.lobby_name,
                l.host_name,
                if l.module.is_empty() { "loading" } else { &l.module },
                l.players,
                l.max_players,
                if l.has_password { "Password REQUIRED" } else { "Open Lobby" },
                if l.hotjoin { "Open" } else { "Locked" },
                src,
                l.address,
                compat,
                self.online_status,
            )
        } else {
            format!(
                "No live lobbies detected yet. Hosts on your LAN / Radmin VPN appear automatically, and public internet lobbies appear when a Directory URL is set in Lobby Settings. You can also type or paste a host's IP below. Status: {}",
                self.online_status
            )
        };
        self.desc.set(w, text.as_bytes())
    }

    fn start_join_target(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, raw_addr: String, requires_pw: bool) -> Res<()> {
        if self.joining.is_some() {
            return Ok(());
        }
        if requires_pw && self.join_password.is_empty() {
            self.editing = Some(BrowserField::Password);
            self.labels(w)?;
            return self.desc.set(w, b"This lobby requires a password. Type the password now and press Enter, then click Join Selected Lobby.");
        }
        let address = match coop::normalize_address(&raw_addr) {
            Ok(a) => a,
            Err(e) => {
                let text = format!("Select a lobby or enter a host IP first ({e}).");
                return self.desc.set(w, text.as_bytes());
            }
        };
        let _ = self.prefs.save();
        let progress = Arc::new(Mutex::new(format!("Connecting to {address}...")));
        let result = Arc::new(Mutex::new(None));
        let (p2, r2, a2, name, pw) = (
            progress.clone(),
            result.clone(),
            address.clone(),
            self.prefs.name.clone(),
            self.join_password.clone(),
        );
        let game = GAME.with(|g| g.borrow().clone());
        cx.log.push(format!("server browser: joining {address} as {name}"));
        let spawned = std::thread::Builder::new().name("coop-join".into()).spawn(move || {
            let report = |line: &str| {
                println!("coop: {line}");
                *p2.lock().unwrap_or_else(|e| e.into_inner()) = line.to_string();
            };
            let r = coop::download(&game, &a2, &name, &pw, &report);
            *r2.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        });
        if let Err(e) = spawned {
            let text = format!("Could not start the connection: {e}");
            return self.desc.set(w, text.as_bytes());
        }
        self.joining = Some(Joining { progress, result, address, password: self.join_password.clone() });
        self.labels(w)?;
        self.show_selected_details(w)
    }
}

impl OptScreen for ServerBrowserScreen {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn controls(&self) -> crate::gui::Controls {
        let mut c = self.p.controls.clone();
        c.extend(self.rows.rows.iter().enumerate().map(|(i, &r)| (format!("LOBBY{i}"), Class::Button, r)));
        c
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        self.labels(w)?;
        self.sync_lobbies(w)?;
        cx.log.push("coop server browser up".into());
        Ok(())
    }

    fn update(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        self.sync_lobbies(w)?;
        let Some(j) = self.joining.as_ref() else { return Ok(()) };
        let progress = j.progress.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let result = j.result.lock().unwrap_or_else(|e| e.into_inner()).take();
        let address = j.address.clone();
        let password = j.password.clone();
        if progress != self.shown_progress {
            self.shown_progress = progress;
            let text = self.shown_progress.clone();
            self.desc.set(w, text.as_bytes())?;
        }
        match result {
            Some(Ok(dl)) => {
                let bic_path = coop::guest_bic_path();
                let bic = bic_path.is_file().then_some(bic_path);
                let needs_character = dl.free_companions == 0 && bic.is_none();
                cx.log.push(format!(
                    "server browser: joined {} (module {}, free_companions {}, needs_character {})",
                    dl.save.display(),
                    dl.module,
                    dl.free_companions,
                    needs_character
                ));
                set_action(Action::Join {
                    address,
                    name: self.prefs.name.clone(),
                    password,
                    save: dl.save,
                    bic,
                    needs_character,
                });
                self.joining = None;
                self.close = true;
            }
            Some(Err(e)) => {
                cx.log.push(format!("server browser: join failed: {e}"));
                self.joining = None;
                if e.to_ascii_lowercase().contains("password") {
                    self.editing = Some(BrowserField::Password);
                    self.join_password.clear();
                }
                self.labels(w)?;
                let text = format!("Could not join: {e}");
                self.desc.set(w, text.as_bytes())?;
            }
            None => {}
        }
        Ok(())
    }

    fn input(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut OCtx, event: u32) -> Res<Act> {
        if self.editing.is_some() {
            return Ok(Act::Done);
        }
        match event {
            EV_BACK | 0x2e if self.joining.is_none() => Ok(Act::Close),
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, c: u32) -> Res<Act> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        if self.joining.is_some() && tag != "BTN_BACK" {
            return Ok(Act::Done);
        }
        if self.editing.is_some() {
            self.editing = None;
            let _ = self.prefs.save();
        }
        // Clicking a row in LB_OPTIONS selects that lobby.
        if let Some(idx) = self.rows.rows.iter().position(|&r| r == c) {
            if idx < self.lobbies.len() {
                self.selected = Some(idx);
                gui_menu::select(w, self.rows.list, idx as i32)?;
                self.labels(w)?;
                self.show_selected_details(w)?;
            }
            return Ok(Act::Done);
        }
        if c == self.rows.list {
            if let Some((idx, _)) = gui_menu::selected(w, self.rows.list)?
                && idx < self.lobbies.len()
            {
                self.selected = Some(idx);
                self.labels(w)?;
                self.show_selected_details(w)?;
            }
            return Ok(Act::Done);
        }
        match tag.as_str() {
            "BTN_BACK" => {
                if self.joining.is_some() {
                    self.joining = None;
                    self.labels(w)?;
                    return self.desc.set(w, b"Join cancelled.").map(|_| Act::Done);
                }
                let _ = self.prefs.save();
                return Ok(Act::Close);
            }
            "BTN_DEFAULT" => {
                self.scanner.refresh();
                self.desc.set(w, b"Refreshing LAN and online server browser...")?;
            }
            "BTN_JOIN_SEL" => {
                if let Some(l) = self.selected.and_then(|i| self.lobbies.get(i)).cloned() {
                    if !l.hotjoin {
                        return self.desc.set(w, b"Hotjoin is locked on this lobby.").map(|_| Act::Done);
                    }
                    self.start_join_target(w, cx, l.address, l.has_password)?;
                } else {
                    let addr = self.prefs.address.clone();
                    self.start_join_target(w, cx, addr, false)?;
                }
            }
            "BTN_JOIN_PW" => {
                self.editing = Some(BrowserField::Password);
                self.join_password.clear();
                self.labels(w)?;
                self.desc.set(w, b"Type the lobby password, then press Enter.")?;
            }
            "BTN_DIRECT_IP" => {
                self.selected = None;
                self.editing = Some(BrowserField::DirectAddress);
                self.labels(w)?;
                self.desc.set(w, b"Type the host's IP address (e.g. 192.168.1.20 or Radmin/Tailscale IP; ';' types ':'), then press Enter.")?;
            }
            "BTN_PASTE_IP" => match clipboard_text() {
                Some(t) if !t.trim().is_empty() => {
                    self.selected = None;
                    self.prefs.address = t.trim().chars().filter(|c| !c.is_whitespace()).take(80).collect();
                    let _ = self.prefs.save();
                    self.labels(w)?;
                    let msg = format!("Pasted Direct IP: {}. Click Join Direct IP to connect.", self.prefs.address);
                    self.desc.set(w, msg.as_bytes())?;
                }
                _ => self.desc.set(w, b"The clipboard has no text.")?,
            },
            _ => {}
        }
        Ok(Act::Done)
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx, c: u32) -> Res<()> {
        if self.joining.is_some() {
            return Ok(());
        }
        if let Some(idx) = self.rows.rows.iter().position(|&r| r == c) {
            if idx < self.lobbies.len() {
                self.selected = Some(idx);
                self.labels(w)?;
                return self.show_selected_details(w);
            }
            return Ok(());
        }
        let tag = self.p.tag(c).unwrap_or("");
        match tag {
            "BTN_JOIN_SEL" => self.show_selected_details(w),
            "BTN_JOIN_PW" => self.desc.set(w, b"Password: click and type the lobby password before joining a locked game."),
            "BTN_DIRECT_IP" => self.desc.set(w, b"Direct IP: click to type a host IP/hostname manually instead of selecting from the lobby list."),
            "BTN_PASTE_IP" => self.desc.set(w, b"Paste IP: paste a host address from the clipboard (Discord, Radmin VPN, Tailscale)."),
            "BTN_DEFAULT" => self.desc.set(w, b"Refresh: re-scan LAN / VPN and query the Public Master Lobby Directory."),
            "BTN_BACK" => self.desc.set(w, b"Return to the Co-op menu."),
            _ => Ok(()),
        }
    }

    fn text_key(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx, key: KeyCode) -> Res<bool> {
        let Some(field) = self.editing else { return Ok(false) };
        let keep = match field {
            BrowserField::Password => edit_text(&mut self.join_password, key, TextMode::Password, 48),
            BrowserField::DirectAddress => edit_text(&mut self.prefs.address, key, TextMode::Address, 64),
        };
        if !keep {
            self.editing = None;
            let _ = self.prefs.save();
        }
        self.labels(w)?;
        Ok(true)
    }

    fn wants_close(&self) -> bool {
        self.close
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_type_addresses_names_passwords_and_urls() {
        let addr: String = [KeyCode::Digit1, KeyCode::Digit9, KeyCode::Digit2, KeyCode::Period, KeyCode::Numpad1, KeyCode::Semicolon, KeyCode::Digit5]
            .into_iter()
            .filter_map(|k| key_char(k, TextMode::Address))
            .collect();
        assert_eq!(addr, "192.1:5");
        assert_eq!(key_char(KeyCode::Space, TextMode::Address), None);
        assert_eq!(key_char(KeyCode::Space, TextMode::Name), Some(' '));
        assert_eq!(key_char(KeyCode::Slash, TextMode::Url), Some('/'));
        assert_eq!(key_char(KeyCode::Semicolon, TextMode::Url), Some(':'));
        assert_eq!(mask_pw(""), "");
        assert_eq!(mask_pw("secret"), "******");
    }
}
