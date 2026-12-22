//! The main menu's Co-op: its button (between Load Game and Movies) and its screen.
//!
//! The screen is built on the options' section list (`optionsmain_p`: big buttons, a description
//! box), so it looks like the game's own menus:
//!
//! - **Host a New Game**: opens Character Creation, then starts a brand-new game hosting co-op
//!   (`--bic FILE --coop-host PORT`).
//! - **Host from Save**: opens Load Game; the save picked starts hosting (`--coop-host PORT`).
//! - **Join a Game**: downloads the host's game (progress in the description box). If the host has
//!   a free companion, starts right away; if not (e.g. a brand-new game on the Ebon Hawk/Peragus),
//!   uses the guest's CharGen character (`coop/guest.bic`) — or opens Character Creation first if
//!   the guest hasn't created one yet — and joins as an extra party member until companions join.
//! - **Guest Character**: opens Character Creation anytime to create or replace the guest's own
//!   co-op character.
//! - **Host Address**, **Paste Address**, **Your Name**: click, type, Enter.
//!
//! What the screen decides is left in [`take_action`] for gui.rs, which runs Character Creation /
//! Load Game or closes the menu and starts the game process (newgame.rs).

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{control, navigable};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res};
use winit::keyboard::KeyCode;

use crate::coop::{self, Downloaded, Prefs};
use crate::gui::ResHost;
use crate::gui_menu::{self, Act, EV_BACK, Panel, TextBox};
use crate::gui_options::{OCtx, OptScreen};

/// What the Co-op screen asked the menu to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Open Character Creation for the host, then launch a new game hosting on `port`.
    HostNew { port: u16, name: String },
    /// Pick an existing save to host from.
    HostSave { port: u16, name: String },
    /// Open Character Creation to create or replace the guest's own co-op character (`guest.bic`),
    /// then return to the Co-op screen.
    CreateGuestCharacter,
    /// Play the host's game (downloaded into `save`). When `needs_character` is true (host has no
    /// free companion yet and guest has no saved `guest.bic`), gui.rs opens Character Creation
    /// first and then launches straight into the host's game.
    Join {
        address: String,
        name: String,
        save: PathBuf,
        bic: Option<PathBuf>,
        needs_character: bool,
    },
}

thread_local! {
    static ACTION: RefCell<Option<Action>> = const { RefCell::new(None) };
    static GAME: RefCell<PathBuf> = const { RefCell::new(PathBuf::new()) };
}

/// The game folder the screen's download checks its files against (gui.rs sets it).
pub fn set_game(game: &std::path::Path) {
    GAME.with(|g| *g.borrow_mut() = game.to_path_buf());
}

pub fn take_action() -> Option<Action> {
    ACTION.with(|a| a.borrow_mut().take())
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
    // The buttons below Load Game, top to bottom, each down one place.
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
    // Up and down: Load Game, Co-op, Movies.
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

// --- the screen -------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Address,
    Name,
}

/// The join's download, on a thread of its own.
struct Joining {
    progress: Arc<Mutex<String>>,
    result: Arc<Mutex<Option<Result<Downloaded, String>>>>,
    address: String,
}

pub struct CoopScreen {
    p: Panel,
    desc: TextBox,
    prefs: Prefs,
    editing: Option<Field>,
    joining: Option<Joining>,
    shown_progress: String,
    close: bool,
    addresses: Vec<String>,
    guest_char_name: Option<String>,
}

/// The five built-in section buttons of `optionsmain_p`, renamed for Co-op; two more buttons
/// (`BTN_PASTE`, `BTN_NAME`) are cloned cleanly underneath using the same pitch.
const RENAMES: [(&str, &str); 5] = [
    ("BTN_GAMEPLAY", "BTN_HOST_NEW"),
    ("BTN_FEEDBACK", "BTN_HOST"),
    ("BTN_AUTOPAUSE", "BTN_JOIN"),
    ("BTN_GRAPHICS", "BTN_GUEST_CHAR"),
    ("BTN_SOUND", "BTN_ADDRESS"),
];

const ALL_BUTTONS: [&str; 7] = [
    "BTN_HOST_NEW",
    "BTN_HOST",
    "BTN_JOIN",
    "BTN_GUEST_CHAR",
    "BTN_ADDRESS",
    "BTN_PASTE",
    "BTN_NAME",
];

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
            if let Some((_, to)) = RENAMES.iter().find(|(from, _)| *from == c.0) {
                c.0 = to.to_string();
            }
        }
        // Add two extra native-styled section buttons (BTN_PASTE and BTN_NAME) directly beneath
        // BTN_ADDRESS using the exact layout pitch between rows 4 and 5.
        if let (Some(btn_4), Some(btn_5)) = (p.get("BTN_GUEST_CHAR"), p.get("BTN_ADDRESS")) {
            let e4 = gui_menu::extent_of(w, btn_4 + control::EXTENT)?;
            let e5 = gui_menu::extent_of(w, btn_5 + control::EXTENT)?;
            let pitch = (e5[1] - e4[1]).max(e5[3] + 4);
            let mut prev = btn_5;
            for (idx, tag) in [(1i32, "BTN_PASTE"), (2i32, "BTN_NAME")] {
                let ext = [e5[0], e5[1] + pitch * idx, e5[2], e5[3]];
                let btn = w.new_control(Class::Button)?;
                let ext_at = gui_menu::put_extent(w, ext)?;
                w.vcall(btn, gui_menu::V_INITIALIZE_LIKE, &[ext_at, btn_5, 1f32.to_bits()])?;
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
        }
        for tag in ALL_BUTTONS {
            if let Some(c) = p.get(tag) {
                w.w32(c + control::CUSTOM, 0)?;
                w.tcall(gui_menu::F_BORDER_SET_PULSING, c + tsl_gui::obj::button::HILIGHT + tsl_gui::obj::border::PARAMS, &[1, 1, 0])?;
                w.reset_scratch();
            }
        }
        gui_menu::set_text(w, &p, "LBL_TITLE", b"Co-op")?;
        let desc = TextBox::new(w, p.get("LB_DESC").unwrap_or(0))?;
        if let Some(c) = p.get("BTN_HOST_NEW") {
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
            editing: None,
            joining: None,
            shown_progress: String::new(),
            close: false,
            addresses: Vec::new(),
            guest_char_name,
        })
    }

    fn labels(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let caret = |on: bool| if on { "_" } else { "" };
        let address = if self.prefs.address.is_empty() && self.editing != Some(Field::Address) {
            "(click to type)".to_string()
        } else {
            self.prefs.address.clone()
        };
        let guest_char = match &self.guest_char_name {
            Some(name) => format!("Guest Character: {name}"),
            None => "Guest Character: Create".to_string(),
        };
        let lines = [
            ("BTN_HOST_NEW", "Host a New Game".to_string()),
            ("BTN_HOST", "Host from Save".to_string()),
            ("BTN_JOIN", if self.joining.is_some() { "Joining...".to_string() } else { "Join a Game".to_string() }),
            ("BTN_GUEST_CHAR", guest_char),
            ("BTN_ADDRESS", format!("Host Address: {address}{}", caret(self.editing == Some(Field::Address)))),
            ("BTN_PASTE", "Paste Address".to_string()),
            ("BTN_NAME", format!("Your Name: {}{}", self.prefs.name, caret(self.editing == Some(Field::Name)))),
        ];
        for (tag, text) in lines {
            gui_menu::set_text(w, &self.p, tag, text.as_bytes())?;
        }
        Ok(())
    }

    fn describe(&mut self, w: &mut MemWorld<ResHost>, tag: &str) -> Res<()> {
        if self.joining.is_some() {
            let text = self.shown_progress.clone();
            return self.desc.set(w, text.as_bytes());
        }
        let port = self.prefs.port;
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
            "BTN_HOST_NEW" => {
                let here = host_ips();
                format!(
                    "Host a New Game: create your character and start a brand-new co-op campaign from the beginning. Until companions join your party, your friend plays their own custom character beside you, then automatically takes over a companion once one joins. Tell your friend to join: {here}. Over the internet, use Radmin VPN or Tailscale on both PCs, or forward TCP port {port}."
                )
            }
            "BTN_HOST" => {
                let here = host_ips();
                format!(
                    "Host from Save: pick an existing save to load and host co-op. If your party has a companion, your friend plays them; if you are solo, they join with their custom character until a companion joins. Tell your friend to join: {here}. Windows Firewall must allow Project Redemption on TCP port {port}."
                )
            }
            "BTN_JOIN" => "Join a Game: connect to the host address below and enter their game. If the host has no free companion yet (such as a new game), you will create your own character and join as an extra party member until companions are available. Both PCs need the same KOTOR II install and mods.".to_string(),
            "BTN_GUEST_CHAR" => match &self.guest_char_name {
                Some(name) => format!("Guest Character ({name}): click to open Character Creation and make a new custom co-op character. Used automatically whenever you join a host who does not have a free companion yet."),
                None => "Guest Character: open Character Creation to build your own co-op character in advance. Used automatically whenever you join a host's new game or solo save until companions join the party.".to_string(),
            },
            "BTN_ADDRESS" => format!("The host's address: an IP address (192.168.1.20), Radmin/Tailscale IP, or host name, with :port when it is not {port}. Click, type, then press Enter. Shift isn't read: ';' types ':'."),
            "BTN_PASTE" => "Paste the host's address from the clipboard (copied from Discord, a text message, ...).".to_string(),
            "BTN_NAME" => "The name the other player sees. Click, type, then press Enter.".to_string(),
            "BTN_BACK" => "Return to the main menu.".to_string(),
            _ => return Ok(()),
        };
        self.desc.set(w, text.as_bytes())
    }

    fn start_join(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        if self.joining.is_some() {
            return Ok(());
        }
        let address = match coop::normalize_address(&self.prefs.address) {
            Ok(a) => a,
            Err(e) => {
                let text = format!("Type the host's address first ({e}).");
                return self.desc.set(w, text.as_bytes());
            }
        };
        let _ = self.prefs.save();
        let progress = Arc::new(Mutex::new(format!("Connecting to {address}...")));
        let result = Arc::new(Mutex::new(None));
        let (p2, r2, a2, name) = (progress.clone(), result.clone(), address.clone(), self.prefs.name.clone());
        let game = GAME.with(|g| g.borrow().clone());
        cx.log.push(format!("coop menu: joining {address} as {name}"));
        let spawned = std::thread::Builder::new().name("coop-join".into()).spawn(move || {
            let report = |line: &str| {
                println!("coop: {line}");
                *p2.lock().unwrap_or_else(|e| e.into_inner()) = line.to_string();
            };
            let r = coop::download(&game, &a2, &name, &report);
            *r2.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        });
        if let Err(e) = spawned {
            let text = format!("Could not start the connection: {e}");
            return self.desc.set(w, text.as_bytes());
        }
        self.joining = Some(Joining { progress, result, address });
        self.labels(w)?;
        self.describe(w, "BTN_JOIN")
    }

    fn paste(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        match clipboard_text() {
            Some(t) if !t.trim().is_empty() => {
                self.prefs.address = t.trim().chars().filter(|c| !c.is_whitespace()).take(80).collect();
                let _ = self.prefs.save();
                self.labels(w)?;
                let text = format!("Pasted: {}", self.prefs.address);
                self.desc.set(w, text.as_bytes())
            }
            _ => self.desc.set(w, b"The clipboard has no text."),
        }
    }

    fn type_key(&mut self, w: &mut MemWorld<ResHost>, key: KeyCode) -> Res<bool> {
        let Some(field) = self.editing else { return Ok(false) };
        let text = match field {
            Field::Address => &mut self.prefs.address,
            Field::Name => &mut self.prefs.name,
        };
        match key {
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Escape | KeyCode::Tab => {
                self.editing = None;
                let _ = self.prefs.save();
            }
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Delete => text.clear(),
            k => {
                let Some(ch) = key_char(k, field) else { return Ok(true) };
                if text.chars().count() < 64 {
                    // A name's first letter upper case: the shift key isn't read.
                    if field == Field::Name && text.is_empty() {
                        text.extend(ch.to_uppercase());
                    } else {
                        text.push(ch);
                    }
                }
            }
        }
        self.labels(w)?;
        Ok(true)
    }
}

/// The character a key types into the field (the shift key isn't read: letters are lower case,
/// `;` stands for `:`).
fn key_char(key: KeyCode, field: Field) -> Option<char> {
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
        Space if field == Field::Name => ' ',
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

/// The clipboard's text (PowerShell's Get-Clipboard on Windows: no clipboard crate in the engine).
#[cfg(windows)]
fn clipboard_text() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", "Get-Clipboard -Raw"]).creation_flags(CREATE_NO_WINDOW).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(not(windows))]
fn clipboard_text() -> Option<String> {
    None
}

impl OptScreen for CoopScreen {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        self.guest_char_name = coop::guest_character_name(&coop::guest_bic_path());
        self.labels(w)?;
        self.describe(w, "BTN_HOST_NEW")?;
        cx.log.push(format!(
            "coop menu up (name {:?}, address {:?}, port {}, guest_char {:?})",
            self.prefs.name, self.prefs.address, self.prefs.port, self.guest_char_name
        ));
        Ok(())
    }

    fn update(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        let Some(j) = self.joining.as_ref() else { return Ok(()) };
        let progress = j.progress.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let result = j.result.lock().unwrap_or_else(|e| e.into_inner()).take();
        let address = j.address.clone();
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
                    "coop menu: the host's game is in {} (module {}, free_companions {}, needs_character {})",
                    dl.save.display(),
                    dl.module,
                    dl.free_companions,
                    needs_character
                ));
                set_action(Action::Join {
                    address,
                    name: self.prefs.name.clone(),
                    save: dl.save,
                    bic,
                    needs_character,
                });
                self.joining = None;
                self.close = true;
            }
            Some(Err(e)) => {
                cx.log.push(format!("coop menu: the join failed: {e}"));
                self.joining = None;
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
        match tag.as_str() {
            "BTN_BACK" => {
                if self.joining.is_some() {
                    // The thread finishes on its own; its result is dropped.
                    self.joining = None;
                    self.labels(w)?;
                    return self.desc.set(w, b"Join cancelled.").map(|_| Act::Done);
                }
                let _ = self.prefs.save();
                return Ok(Act::Close);
            }
            "BTN_HOST_NEW" => {
                let _ = self.prefs.save();
                cx.log.push(format!("coop menu: host new game on port {}", self.prefs.port));
                set_action(Action::HostNew { port: self.prefs.port, name: self.prefs.name.clone() });
                return Ok(Act::Close);
            }
            "BTN_HOST" => {
                let _ = self.prefs.save();
                cx.log.push(format!("coop menu: host from save on port {}", self.prefs.port));
                set_action(Action::HostSave { port: self.prefs.port, name: self.prefs.name.clone() });
                return Ok(Act::Close);
            }
            "BTN_JOIN" => self.start_join(w, cx)?,
            "BTN_GUEST_CHAR" => {
                let _ = self.prefs.save();
                cx.log.push("coop menu: open Character Creation for guest character".into());
                set_action(Action::CreateGuestCharacter);
                return Ok(Act::Close);
            }
            "BTN_ADDRESS" => {
                self.editing = Some(Field::Address);
                self.labels(w)?;
                self.describe(w, "BTN_ADDRESS")?;
            }
            "BTN_NAME" => {
                self.editing = Some(Field::Name);
                self.prefs.name.clear();
                self.labels(w)?;
                self.describe(w, "BTN_NAME")?;
            }
            "BTN_PASTE" => self.paste(w)?,
            _ => {}
        }
        Ok(Act::Done)
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx, c: u32) -> Res<()> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        self.describe(w, &tag)
    }

    fn text_key(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx, key: KeyCode) -> Res<bool> {
        self.type_key(w, key)
    }

    fn wants_close(&self) -> bool {
        self.close
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_type_an_address() {
        let typed: String = [KeyCode::Digit1, KeyCode::Digit9, KeyCode::Digit2, KeyCode::Period, KeyCode::Numpad1, KeyCode::Semicolon, KeyCode::Digit5]
            .into_iter()
            .filter_map(|k| key_char(k, Field::Address))
            .collect();
        assert_eq!(typed, "192.1:5");
        assert_eq!(key_char(KeyCode::Space, Field::Address), None);
        assert_eq!(key_char(KeyCode::Space, Field::Name), Some(' '));
    }
}
