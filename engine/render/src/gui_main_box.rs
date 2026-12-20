use super::*;

use tsl_render::chargen_events::{Effect, With, fun};
use tsl_render::main_menu_events as mm;

/// A message box the main menu raised (the low disk space box, the mods box).
pub(super) struct MainBox {
    panel: u32,
    allow_cancel: bool,
    callback: Callback,
}

/// What the box's OK runs (CSWGuiMessageBox::SetCallback's function).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Callback {
    /// : PostQuitMessage(0), the window closes.
    Quit,
    /// : the mods folder toggled (its text and the client's refresh: gui_mainmenu.rs `toggle_mods`).
    ToggleMods,
}

impl Gui {
    /// The free bytes of the saves folder: TSL_FREE_DISK_BYTES (a headless check's stand-in), else the volume's.
    fn saves_free_bytes(&self) -> u64 {
        std::env::var("TSL_FREE_DISK_BYTES").ok().and_then(|v| v.parse::<u64>().ok()).or_else(|| crate::saveslots::free_disk_bytes(&self.saves)).unwrap_or(u64::MAX)
    }

    /// The main menu is made and added: the constructor's tail, then OnPanelAdded.
    pub(super) fn main_menu_started(&mut self) {
        self.main_menu_tail();
        let free = self.saves_free_bytes();
        self.main_menu_added(free);
    }

    /// CSWGuiMainMenu::virtual method with `free` bytes free in SAVES:.
    pub(super) fn main_menu_added(&mut self, free: u64) {
        // CreateDirectory2 of the test folder (SAVES:000001 - AUTOSAVE) in the saves folder: the viewer makes no folder
        // there (a test must not write the player's saves), so it takes the answer from the folder: one that is there
        // and not read-only could be made in.
        let made = {
            let mut probe = self.saves.as_path();
            while !probe.exists() {
                match probe.parent() {
                    Some(p) if !p.as_os_str().is_empty() => probe = p,
                    _ => break,
                }
            }
            std::fs::metadata(probe).is_ok_and(|m| m.is_dir() && !m.permissions().readonly())
        };
        let short = mm::shortfall(free, made);
        // The text of 0xbe61 with CUSTOM0 the megabytes missing (SetCustomToken, then ParseStr).
        let raw = self.world.host.talk(mm::LOW_DISK_BOX);
        let parsed = match short {
            Some(megabytes) => {
                let table = gui_dialog::token_table(&mut self.world.host);
                let mut player = Player::default();
                player.custom.insert(0, mm::megabytes_text(megabytes));
                let talk = |s: u32| self.world.host.talk(s);
                let mut tokens = StandaloneTokens { player: &player, table: &table, tlk: &talk };
                gui_dialog::substitute(&raw, &mut tokens)
            }
            None => raw.clone(),
        };
        let effects = mm::added(free, made, &raw, &parsed);
        println!("mainmenu: OnPanelAdded: {} free in SAVES:, the test folder {}", free, if made { "could be made" } else { "could not be made" });
        let mut text = Vec::new();
        let mut allow_cancel = false;
        for e in effects {
            match e {
                Effect::VirtualWith { slot: fun::BOX_SET_TEXT, args, .. } => {
                    if let Some(With::Text(t)) = args.into_iter().next() {
                        text = t;
                    }
                }
                Effect::Call { function: fun::SET_ALLOW_CANCEL, args, .. } => allow_cancel = args[0] != 0,
                Effect::Call { function: fun::SHOW_MOUSE, .. } => println!("mainmenu: ShowMouse(0xffff)"),
                // The box goes up as the last call, the manager's AddPanel.
                Effect::CallWith { function: fun::ADD_PANEL, .. } => {
                    println!("mainmenu: message {:#x}: {}", mm::LOW_DISK_BOX, String::from_utf8_lossy(&text));
                    if let Err(e) = self.main_box_up(&text, allow_cancel, Callback::Quit) {
                        eprintln!("mainmenu: the low disk space box: {e}");
                    }
                }
                _ => {}
            }
        }
    }

    /// The tail of the constructor (gui_chargen's `apply` does the same for the menu the class selection's Back remakes).
    fn main_menu_tail(&mut self) {
        for e in mm::constructor_tail() {
            match e {
                Effect::CleanDirectory(alias) => println!("mainmenu: CleanDirectory {alias}: nothing held (the viewer's stashes are the play session's)"),
                Effect::CallWith { function: fun::REMOVE_FILE, args, .. } => {
                    if let Some(With::Text(t)) = args.first() {
                        println!("mainmenu: RemoveFile {}: nothing held", String::from_utf8_lossy(t));
                    }
                }
                Effect::Call { function: fun::PAUSE_REQUEST, args, .. } => {
                    crate::ui_audio::with(|a| a.pause_request(args[0] as i32, args[1] != 0));
                    println!("mainmenu: audio pause stack ({}, {}): the pause the last game left is popped", args[0], args[1]);
                }
                _ => {}
            }
        }
    }

    /// (the mods button; the control is hidden in the shipped menu, so nothing in the viewer presses it): the
    /// box that says the game must restart, Cancel allowed, whose OK toggles the mods folder.
    #[allow(dead_code)]
    pub(super) fn open_mods_box(&mut self) -> Result<(), String> {
        let effects = mm::mods_button(0);
        let text = effects.iter().find_map(|e| if let Effect::VirtualWith { args, .. } = e { if let Some(With::Text(t)) = args.first() { Some(t.clone()) } else { None } } else { None });
        let text = text.unwrap_or_default();
        println!("mainmenu: the mods box: {}", String::from_utf8_lossy(&text));
        self.main_box_up(&text, true, Callback::ToggleMods)
    }

    /// The box built, added modal (AddPanel(1, 1)) and its buttons put in the controls the clicks look in.
    fn main_box_up(&mut self, text: &[u8], allow_cancel: bool, callback: Callback) -> Result<(), String> {
        let (panel, ok, cancel) = gui_chargen::build_message_box(&mut self.world, text, allow_cancel).map_err(stop)?;
        let m = self.world.manager;
        self.world.tcall(F_ADD_PANEL, m, &[panel, 1, 1]).map_err(stop)?;
        self.world.reset_scratch();
        self.panels.push(panel);
        self.controls.push(("BTN_OK".to_string(), Class::Button, ok));
        self.controls.push(("BTN_CANCEL".to_string(), Class::Button, cancel));
        self.main_box = Some(MainBox { panel, allow_cancel, callback });
        Ok(())
    }

    /// OK or Cancel of the box: it comes down; OK runs the callback.
    pub(super) fn main_box_click(&mut self, tag: &str) -> bool {
        let Some(b) = self.main_box.as_ref() else { return false };
        let ok = match tag {
            "BTN_OK" => true,
            "BTN_CANCEL" if b.allow_cancel => false,
            _ => return true,
        };
        let (panel, callback) = (b.panel, b.callback);
        self.main_box = None;
        let m = self.world.manager;
        let _ = self.world.tcall(gui_menu::F_REMOVE_PANEL, m, &[panel]);
        self.world.reset_scratch();
        self.panels.retain(|&p| p != panel);
        self.controls.retain(|c| c.0 != "BTN_OK" && c.0 != "BTN_CANCEL");
        println!("mainmenu: the box answered {}", if ok { "OK" } else { "Cancel" });
        if ok {
            match callback {
                Callback::Quit => {
                    println!("mainmenu: : PostQuitMessage(0)");
                    self.done = true;
                }
                Callback::ToggleMods => println!("mainmenu: : the mods folder toggled"),
            }
        }
        true
    }

    /// A key while the box is up: the manager hands the top modal panel the event (Escape's 0xdf is back 0x28)
    /// CSWGuiMessageBox::virtual method (message_box.rs) answers back with Cancel when the box allows it and OK when not
    /// accept (0x27) goes on to the panel's active control, OK.
    pub(super) fn main_box_key(&mut self, key: KeyCode) -> bool {
        let Some(b) = self.main_box.as_ref() else { return false };
        let allow_cancel = b.allow_cancel;
        match key {
            KeyCode::Enter | KeyCode::NumpadEnter => self.main_box_click("BTN_OK"),
            KeyCode::Escape | KeyCode::Backspace => {
                let mut mb = tsl_render::message_box::MessageBox::default();
                mb.set_allow_cancel(u32::from(allow_cancel));
                mb.input(tsl_render::message_box::EV_BACK, 1);
                self.main_box_click(if mb.flags & 1 != 0 { "BTN_OK" } else { "BTN_CANCEL" })
            }
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_disk_raises_the_box_and_its_ok_quits() {
        let Some(game) = tsl_render::steam_install() else { return };
        let Ok(mut gui) = Gui::new(&Args::new(game)) else { return };
        // The viewer's own menu was made on this machine's disk: with room (the box answers none), none.
        gui.main_box_click("BTN_OK");
        gui.done = false;
        gui.main_menu_added(0);
        assert!(gui.main_box.is_some(), "a full disk raises the box");
        assert!(gui.controls.iter().any(|c| c.0 == "BTN_OK"));
        assert!(!gui.done);
        // The box allows no Cancel: Escape is OK's answer, and OK quits.
        assert!(gui.main_box_key(KeyCode::Escape));
        assert!(gui.main_box.is_none() && gui.done);
        gui.done = false;
        gui.main_menu_added(100_000_000_000);
        assert!(gui.main_box.is_none() && !gui.done);
    }
}
