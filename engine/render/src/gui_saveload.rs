//! The save and load screen (CSWGuiSaveLoad, saveload_p.gui) standalone, and the save game's
//! name box (CSWGuiSaveGameEditBox / CSWGuiSaveNamePanel, savename_p.gui):, "Save and
//! load (wave 4)".
//!
//! The free disk space check before a save (the message 0xbe72) is saveslots.rs `space_shortfall`.
//!
//! Not here: the live service's
//! content marks (LIVE1..6) and the cloud save check box (CB_CLOUDSAVE, which saveload_p.gui
//! doesn't have), the confirmation that an autosave
//! restores through pifo.ifo.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{control, editbox, edit_text};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};

use crate::gui::ResHost;
use crate::gui_dialog;
use crate::gui_menu::{self, Act, Ctx, Panel, Request, Rows, Screen};
use crate::saveslots::{self, Slot};

/// saveload_p's loads, in the constructor's order (it loads CB_CLOUDSAVE last, which the .gui lacks).
const LOADS: [&str; 18] = [
    "LBL_PANELNAME", "LBL_SCREENSHOT", "LBL_PLANETNAME", "LBL_AREANAME", "LBL_PM1", "LBL_PM2", "LBL_PM3", "LB_GAMES", "LBL_PCNAME", "LBL_TIMEPLAYED", "BTN_SAVELOAD", "BTN_BACK", "BTN_DELETE",
    "BTN_FILTER", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LBL_BAR4",
];
/// savename_p's: the constructor.
const NAME_LOADS: [&str; 4] = ["BTN_OK", "BTN_CANCEL", "EDITBOX", "LBL_TITLE"];

/// An entry's height (the constructor's extent {0, 0, 0, 0x24}).
const ROW_HEIGHT: i32 = 0x24;
/// The save game's name: CSWGuiSaveGameEditBox's limit (the constructor's 0x10).
const NAME_LIMIT: usize = 16;

/// Strrefs: the panel's names, the entries' texts, ShowGame's, the confirmations.
const LOAD_GAME: u32 = 0x631;
const LOAD: u32 = 0x635;
const NEW_SLOT: u32 = 0x636;
const OVERWRITE: u32 = 0x637;
const DELETE: u32 = 0x638;
const AUTO_SAVE: u32 = 0x639;
const LOAD_CONFIRM: u32 = 0x7d9b;
const QUICK_SAVE: u32 = 0xbe70;
const ENTRY_TEXT: u32 = 0xbe71;
const TIME_PLAYED: u32 = 0xbe73;
const DATE: u32 = 0xbfe6;
const NO_SAVES: u32 = 0x1f60f;
const MAX_SAVES: u32 = 0xa5fa;
/// box when the load screen finds no saves at all: "You have no Saved Games."
const NO_SAVED_GAMES: u32 = 0xa5fb;

/// : whether the game runs modded (the main menu's mods folder, or a Workshop item
/// ). The viewer has neither: an entry is greyed when its save is marked modded (CHEATUSED bit 1).
const GAME_MODDED: bool = false;
const F_MANAGER_MOUSE_MOVE: u32 = 0x0041_2c00;
const F_STORE_MOUSE: u32 = 0x0041_4150;
const F_EDIT_TAKE_FOCUS: u32 = 0x0042_15e0;

const F_EDIT_SET_VALUE: u32 = 0x0041_7dd0;
const F_EDIT_ADD_CHAR: u32 = 0x0041_7c80;
const F_EDIT_REMOVE_LAST: u32 = 0x0041_7b30;
const F_PANEL_CENTER: u32 = 0x0040_ea00;

/// The pictures made at run time take a new name each (the renderers cache by name).
static PICTURES: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Load,
    Save,
}

/// What the screen decided.
#[derive(Clone, Debug)]
pub enum Outcome {
    /// A slot to load.
    Load(Slot),
    /// A slot to write: its number, folder name and the name typed.
    Save { number: u32, folder: String, name: String },
}

/// What a confirmation's OK does.
#[derive(Clone, Copy, Debug)]
enum Then {
    /// on the row.
    Load(usize),
    /// on the row: the name box with the slot's name.
    Overwrite(usize),
    /// on the row.
    Delete(usize),
}

struct MessageBox {
    panel: u32,
    ok: u32,
    cancel: u32,
    then: Option<Then>,
}

struct NameBox {
    p: Panel,
    /// The text so far.
    text: Vec<u8>,
    /// The slot the name is for (a row of the list).
    row: usize,
}

enum Sub {
    None,
    Message(MessageBox),
    Name(NameBox),
}

pub struct SaveLoad {
    p: Panel,
    pub mode: Mode,
    from_menu: bool,
    saves: PathBuf,
    /// The folders read, newest first.
    all: Vec<Slot>,
    names: Vec<String>,
    filter: usize,
    /// The entries shown (the list's items).
    shown: Vec<Slot>,
    rows: Rows,
    /// The row ShowGame last showed.
    details: Option<usize>,
    /// The number a new slot takes and the first free one.
    new_number: u32,
    next_free: u32,
    /// The player's name (the party table's PCNAME) the filter starts on.
    pc_name: String,
    /// The load screen found no saves: its own panel is gone and only the box 0xa5fb is up; the
    /// in-game menu takes the box over (`take_no_saves`).
    no_saves: bool,
    sub: Sub,
    outcome: Option<Outcome>,
    /// Lines for the log.
    pub log: Vec<String>,
    /// The screen closes (Back, or the pick made).
    pub closed: bool,
    /// Last LB_GAMES row click `(row_index, timestamp)` for double-click to save/load.
    last_row_click: Option<(usize, std::time::Instant)>,
}

fn put(w: &mut MemWorld<ResHost>, p: &Panel, tag: &str, text: &[u8]) -> Res<()> {
    gui_menu::set_text(w, p, tag, text)
}

impl SaveLoad {
    /// The constructor: saveload_p built and its texts set (the panel is not added yet).
    pub fn new(w: &mut MemWorld<ResHost>, mode: Mode, saves: &Path, from_menu: bool, pc_name: &str) -> Res<SaveLoad> {
        let loads: Vec<(&str, u32)> = LOADS.iter().map(|t| (*t, 1)).collect();
        let p = gui_menu::build(w, "saveload_p", &loads)?;
        // The four buttons take no highlight of their own (the constructor clears flag 4).
        for t in ["BTN_SAVELOAD", "BTN_BACK", "BTN_DELETE", "BTN_FILTER"] {
            if let Some(c) = p.get(t) {
                w.wbits(c + control::FLAGS, control::HIGHLIGHTS, 0)?;
            }
        }
        // 0x635 / 0x631 in load mode, 0x633 / 0x634 in save mode (the .gui's own).
        if mode == Mode::Load {
            gui_menu::set_strref(w, &p, "BTN_SAVELOAD", LOAD)?;
            gui_menu::set_strref(w, &p, "LBL_PANELNAME", LOAD_GAME)?;
        }
        let list = p.get("LB_GAMES").unwrap_or(0);
        let rows = Rows::new(w, list, Class::Button, ROW_HEIGHT);
        w.reset_scratch();
        Ok(SaveLoad {
            p,
            mode,
            from_menu,
            saves: saves.to_path_buf(),
            all: Vec::new(),
            names: Vec::new(),
            filter: 0,
            shown: Vec::new(),
            rows,
            details: None,
            new_number: 2,
            next_free: 2,
            pc_name: pc_name.to_string(),
            no_saves: false,
            sub: Sub::None,
            outcome: None,
            log: Vec::new(),
            closed: false,
            last_row_click: None,
        })
    }

    pub fn panel(&self) -> &Panel {
        &self.p
    }

    /// The panels to draw, back to front.
    pub fn panels(&self) -> Vec<u32> {
        let mut v = if self.no_saves { Vec::new() } else { vec![self.p.panel] };
        match &self.sub {
            Sub::Message(m) => v.push(m.panel),
            Sub::Name(n) => v.push(n.p.panel),
            Sub::None => {}
        }
        v
    }

    /// The controls by tag, with the message box's and the name box's.
    pub fn controls(&self) -> Vec<(String, Class, u32)> {
        let mut c = if self.no_saves { Vec::new() } else { self.p.controls.clone() };
        // The entries, for the headless steps (click=ROW1).
        for (i, &r) in self.rows.rows.iter().take(self.shown.len()).enumerate() {
            c.push((format!("ROW{i}"), Class::Button, r));
        }
        match &self.sub {
            Sub::Message(m) => {
                c.push(("BTN_OK".into(), Class::Button, m.ok));
                c.push(("BTN_CANCEL".into(), Class::Button, m.cancel));
            }
            Sub::Name(n) => c.extend(n.p.controls.clone()),
            Sub::None => {}
        }
        c
    }

    /// The load screen found no saves: only its box is up.
    pub fn no_saves(&self) -> bool {
        self.no_saves
    }

    pub fn take_outcome(&mut self) -> Option<Outcome> {
        self.outcome.take()
    }

    #[cfg(test)]
    pub fn slots(&self) -> &[Slot] {
        &self.shown
    }

    /// The row selected in the list.
    pub fn selected_row(&self, w: &mut MemWorld<ResHost>) -> Res<Option<usize>> {
        let list = self.p.get("LB_GAMES").unwrap_or(0);
        Ok(gui_menu::selected(w, list)?.map(|s| s.0))
    }

    // --- the list ------------------------------------------------------------------------------

    /// : the folders read and sorted, the filter set to the player's name, and the
    /// list shown; then the list is the active control (the constructor's last steps).
    pub fn opened(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let now = (!self.from_menu).then(tsl_world::save::env::filetime_local_now);
        let (all, new_number, next_free) = saveslots::list_numbered_at(&self.saves, self.mode == Mode::Save, now);
        self.all = all;
        self.new_number = new_number;
        self.next_free = next_free;
        // : with no saves the load screen closes and the box 0xa5fb takes its place.
        if self.mode == Mode::Load && self.all.is_empty() {
            return self.no_saved_games(w);
        }
        self.names = saveslots::pc_names(&self.all);
        self.filter = 0;
        // From the game the party table's PC name: inserted first when no save has it (the names' count of it is 0),
        // else the filter put on it.
        if !self.from_menu && !self.pc_name.is_empty() {
            match self.names.iter().position(|n| n.eq_ignore_ascii_case(&self.pc_name)) {
                Some(i) => self.filter = i,
                None => self.names.insert(0, self.pc_name.clone()),
            }
        }
        self.refresh(w)?;
        if let Some(list) = self.p.get("LB_GAMES") {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[list, 0])?;
            w.reset_scratch();
        }
        self.log.push(format!(
            "saveload: {} screen: {} slots in {}, {} shown{}",
            if self.mode == Mode::Load { "load" } else { "save" },
            self.all.len(),
            self.saves.display(),
            self.shown.len(),
            if self.names.len() > 1 { format!(" for {}", self.names.get(self.filter).map_or("", |n| n.as_str())) } else { String::new() }
        ));
        Ok(())
    }

    /// in load mode with no saves at all: the screen taken off (its panel removed) and the box "You have
    /// no Saved Games." (0xa5fb: no Cancel, no callback) in its place; answered, the screen closes.
    fn no_saved_games(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let m = w.manager;
        w.tcall(gui_menu::F_REMOVE_PANEL, m, &[self.p.panel])?;
        w.reset_scratch();
        self.no_saves = true;
        self.log.push(format!("saveload: load screen: no saves in {}: the screen closes", self.saves.display()));
        self.message(w, NO_SAVED_GAMES, None)
    }

    /// The load screen found no saves: the box's text, the screen's own box taken down (the in-game menu shows the
    /// text in its own box, over the options screen the save screen closed back to, as the engine adds it on the menu's
    /// manager after PopModalPanel).
    pub fn take_no_saves(&mut self, w: &mut MemWorld<ResHost>) -> Res<Option<Vec<u8>>> {
        if !self.no_saves || self.closed {
            return Ok(None);
        }
        let _ = self.drop_sub(w)?;
        self.closed = true;
        Ok(Some(w.host.talk(NO_SAVED_GAMES)))
    }

    /// : the name filter on the label, the details cleared, the entries that pass the
    /// filter (the new slot first in save mode) as the list's items, the first one selected and
    /// shown, or "No Saves" in load mode when there are none.
    fn refresh(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let filter = self.names.get(self.filter).cloned().unwrap_or_default();
        put(w, &self.p, "LBL_PCNAME", filter.as_bytes())?;
        for t in ["LBL_PLANETNAME", "LBL_AREANAME"] {
            put(w, &self.p, t, b"")?;
        }
        for t in ["LBL_PM1", "LBL_PM2", "LBL_PM3", "LBL_SCREENSHOT"] {
            gui_menu::set_fill(w, &self.p, t, "")?;
        }
        gui_menu::set_strref(w, &self.p, "LBL_SCREENSHOT", NEW_SLOT)?;
        let mut shown: Vec<Slot> = self.all.iter().filter(|s| self.names.is_empty() || s.pc_name.eq_ignore_ascii_case(&filter) || s.pc_name.is_empty()).cloned().collect();
        if self.mode == Mode::Save {
            shown.insert(0, Slot::new_entry(self.new_number));
        }
        self.shown = shown;
        let texts: Vec<Vec<u8>> = self.shown.iter().map(|s| self.entry_text(w, s)).collect();
        self.rows.set(w, &texts)?;
        // colour: an entry whose modded mark (CHEATUSED bit 1) is not the game's is greyed
        // (SetDefaultColor); the others keep the list's PROTOITEM's (the rows are reused).
        let list = self.p.get("LB_GAMES").unwrap_or(0);
        let proto = if list == 0 { 0 } else { w.r32(list + tsl_gui::obj::listbox::PROTO)? };
        let mut normal = tsl_render::gui_colours::NORMAL;
        if proto != 0 {
            let at = proto + tsl_gui::obj::button::TEXT + tsl_gui::obj::text::DEFAULT_COLOR;
            for (k, c) in normal.iter_mut().enumerate() {
                *c = w.rf32(at + 4 * k as u32)?;
            }
        }
        for (i, s) in self.shown.iter().enumerate() {
            let greyed = !s.new_slot && (s.flags & saveslots::MODDED != 0) != GAME_MODDED;
            let row = self.rows.rows[i];
            gui_menu::set_default_color_at(w, gui_menu::text_params(Class::Button, row), if greyed { tsl_render::gui_colours::GREY } else { normal })?;
        }
        self.details = None;
        if self.shown.is_empty() {
            if self.mode == Mode::Load {
                gui_menu::set_strref(w, &self.p, "LBL_SCREENSHOT", NO_SAVES)?;
            }
        } else {
            gui_menu::select(w, self.p.get("LB_GAMES").unwrap_or(0), 0)?;
            self.show_game(w, Some(0))?;
        }
        w.reset_scratch();
        Ok(())
    }

    /// The date as makes it.
    fn date(&self, w: &MemWorld<ResHost>, s: &Slot) -> Vec<u8> {
        if s.timestamp == 0 {
            return Vec::new();
        }
        saveslots::substitute(&w.host.talk(DATE), &saveslots::date_tokens(s.timestamp))
    }

    /// : an entry's text. QUICKSAVE and AUTOSAVE are named by the game and dated
    /// the others are "SAVENUMBER : SAVEGAMENAME" and the date; a corrupt one has its folder's
    /// name; a modded save is marked; the new slot says "New Slot".
    fn entry_text(&self, w: &MemWorld<ResHost>, s: &Slot) -> Vec<u8> {
        if s.new_slot {
            return w.host.talk(NEW_SLOT);
        }
        let corrupt = s.flags & saveslots::CORRUPT != 0;
        let mut first = Vec::new();
        if s.number == saveslots::AUTOSAVE {
            first = w.host.talk(AUTO_SAVE);
        } else if !corrupt {
            if s.number == saveslots::QUICKSAVE {
                first = w.host.talk(QUICK_SAVE);
            }
        } else {
            // A corrupt entry keeps the folder's name was handed (all of it: "000000 - QUICKSAVE").
            first = s.folder.clone().into_bytes();
        }
        let date = self.date(w, s);
        let mut text = if s.number == saveslots::QUICKSAVE || s.number == saveslots::AUTOSAVE {
            first.push(b'\n');
            first.extend_from_slice(&date);
            first
        } else {
            // SAVENUMBER through CExoString's int constructor ("%i": signed).
            let tokens = [(s.save_number as i32).to_string(), s.name.clone(), String::from_utf8_lossy(&date).into_owned()];
            saveslots::substitute(&w.host.talk(ENTRY_TEXT), &tokens)
        };
        if s.flags & saveslots::MODDED != 0 {
            let mut t = b"[Modded] ".to_vec();
            t.append(&mut text);
            text = t;
        }
        text
    }

    /// ShowGame for the row: an empty or corrupt entry blanks the details ("New Slot"
    /// over the picture, Delete off); a save shows its picture, the area's two lines, the party's
    /// portraits; the time played always.
    pub fn show_game(&mut self, w: &mut MemWorld<ResHost>, row: Option<usize>) -> Res<()> {
        self.details = row;
        let Some(s) = row.and_then(|r| self.shown.get(r)).cloned() else { return Ok(()) };
        let p = &self.p;
        let mut said = String::new();
        if !s.is_shown() {
            for t in ["LBL_PLANETNAME", "LBL_AREANAME"] {
                put(w, p, t, b"")?;
            }
            for t in ["LBL_PM1", "LBL_PM2", "LBL_PM3", "LBL_SCREENSHOT"] {
                gui_menu::set_fill(w, p, t, "")?;
            }
            gui_menu::set_strref(w, p, "LBL_SCREENSHOT", NEW_SLOT)?;
            if let Some(d) = p.get("BTN_DELETE") {
                w.vcall(d, gui_menu::V_SET_ENABLED, &[0])?;
            }
            said.push_str(if s.new_slot { "a new slot" } else { "an unusable slot" });
        } else {
            if let Some(d) = p.get("BTN_DELETE") {
                w.vcall(d, gui_menu::V_SET_ENABLED, &[1])?;
            }
            let (planet, area) = saveslots::area_lines(&s.area);
            put(w, p, "LBL_PLANETNAME", planet.as_bytes())?;
            put(w, p, "LBL_AREANAME", area.as_bytes())?;
            for (i, t) in ["LBL_PM1", "LBL_PM2", "LBL_PM3"].into_iter().enumerate() {
                gui_menu::set_fill(w, p, t, &s.portraits[i])?;
            }
            // The picture: Screen.tga in the slot's folder (the game adds the folder as a
            // resource directory and names "screen"), or an autosave's named picture.
            let picture = if s.flags & (saveslots::REBOOT_AUTOSAVE | saveslots::PC_AUTOSAVE) == 0 {
                match std::fs::read(s.dir.join("Screen.tga")).ok().and_then(|d| tsl_render::snapshot::read_tga(&d)) {
                    Some((width, height, rgba)) => {
                        let name = format!("sl:{}", PICTURES.fetch_add(1, Ordering::Relaxed));
                        w.host.set_picture(&name, width, height, &rgba);
                        name
                    }
                    None => String::new(),
                }
            } else {
                s.screenshot.clone()
            };
            gui_menu::set_fill(w, p, "LBL_SCREENSHOT", &picture)?;
            put(w, p, "LBL_SCREENSHOT", b"")?;
            if s.flags & saveslots::CHEATED != 0 {
                put(w, p, "LBL_SCREENSHOT", b"Cheat Used")?;
                gui_menu::set_color(w, p, "LBL_SCREENSHOT", tsl_render::gui_colours::YELLOW)?;
                if let Some(c) = p.get("LBL_SCREENSHOT") {
                    w.wbits(c + control::FLAGS, control::VISIBLE, control::VISIBLE)?;
                }
            }
            said = format!("{planet} / {area}, portraits {} {} {}", s.portraits[0], s.portraits[1], s.portraits[2]);
        }
        // The Load or Save button's colours (its text's default and its border's): in load mode a save whose live
        // content is missing (flag bit 5) dark over grey, else normal over dark; Delete's: a save normal over dark, else
        // dark over grey.
        use tsl_render::gui_colours::{DARK, GREY, NORMAL};
        let live_missing = s.flags & 0x20 != 0;
        let (text, border) = if self.mode == Mode::Load && live_missing { (DARK, GREY) } else { (NORMAL, DARK) };
        self.button_colours(w, "BTN_SAVELOAD", text, border)?;
        let save = s.flags & saveslots::VALID != 0;
        let (text, border) = if save { (NORMAL, DARK) } else { (DARK, GREY) };
        self.button_colours(w, "BTN_DELETE", text, border)?;
        let (h, m) = saveslots::hours_minutes(s.played);
        let time = saveslots::substitute(&w.host.talk(TIME_PLAYED), &[(h as i32).to_string(), (m as i32).to_string()]);
        put(w, p, "LBL_TIMEPLAYED", &time)?;
        w.reset_scratch();
        let first = String::from_utf8_lossy(&self.entry_text(w, &s)).replace('\n', " | ");
        self.log.push(format!("saveload: row {} ({}): {first}: {said}; {}", row.unwrap_or(0), s.folder, String::from_utf8_lossy(&time)));
        Ok(())
    }

    /// A button's text colour and its border's colour, as
    /// ShowGame sets them.
    fn button_colours(&self, w: &mut MemWorld<ResHost>, tag: &str, text: [f32; 3], border: [f32; 3]) -> Res<()> {
        let Some(c) = self.p.get(tag) else { return Ok(()) };
        gui_menu::set_default_color_at(w, gui_menu::text_params(Class::Button, c), text)?;
        for (k, v) in border.iter().enumerate() {
            w.wf32(c + tsl_gui::obj::button::BORDER + tsl_gui::obj::border::COLOR + 4 * k as u32, *v)?;
        }
        Ok(())
    }

    // --- the buttons ---------------------------------------------------------------------------

    /// A message box (CSWGuiMessageBox) over the screen with the talk table's `strref` (OK, and
    /// Cancel when `then` is the OK's callback).
    fn message(&mut self, w: &mut MemWorld<ResHost>, strref: u32, then: Option<Then>) -> Res<()> {
        self.message_with(w, strref, None, then)
    }

    /// `message` with CUSTOM0 set first (CTlkTable::SetCustomToken(0, text), then ParseStr).
    fn message_with(&mut self, w: &mut MemWorld<ResHost>, strref: u32, custom0: Option<String>, then: Option<Then>) -> Res<()> {
        let text = match custom0 {
            None => w.host.talk(strref),
            Some(token) => {
                let table = gui_dialog::token_table(&mut w.host);
                let mut player = gui_dialog::Player::default();
                player.custom.insert(0, token);
                let raw = w.host.talk(strref);
                let talk = |s: u32| w.host.talk(s);
                let mut tokens = gui_dialog::StandaloneTokens { player: &player, table: &table, tlk: &talk };
                gui_dialog::substitute(&raw, &mut tokens)
            }
        };
        self.log.push(format!("saveload: message {strref:#x}: {}", String::from_utf8_lossy(&text)));
        let (panel, ok, cancel) = crate::gui_chargen::build_message_box(w, &text, then.is_some())?;
        let m = w.manager;
        w.tcall(gui_menu::F_ADD_PANEL, m, &[panel, 1, 1])?;
        w.reset_scratch();
        self.sub = Sub::Message(MessageBox { panel, ok, cancel, then });
        Ok(())
    }

    fn drop_sub(&mut self, w: &mut MemWorld<ResHost>) -> Res<Sub> {
        let sub = std::mem::replace(&mut self.sub, Sub::None);
        let panel = match &sub {
            Sub::Message(m) => m.panel,
            Sub::Name(n) => n.p.panel,
            Sub::None => 0,
        };
        if panel != 0 {
            let m = w.manager;
            w.tcall(gui_menu::F_REMOVE_PANEL, m, &[panel])?;
            w.reset_scratch();
        }
        if matches!(sub, Sub::Name(_)) {
            self.name_hidden(w)?;
        }
        Ok(sub)
    }

    /// The Load or Save button.
    fn action(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        match self.mode {
            Mode::Load => self.load_button(w),
            Mode::Save => self.save_button(w),
        }
    }

    /// The Load button: from the game a confirmation first (0x7d9b), then the load
    fn load_button(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(row) = self.selected_row(w)? else { return Ok(()) };
        if !self.shown[row].is_shown() {
            return Ok(());
        }
        if self.from_menu {
            self.load_row(row);
            return Ok(());
        }
        self.message(w, LOAD_CONFIRM, Some(Then::Load(row)))
    }

    fn load_row(&mut self, row: usize) {
        let s = self.shown[row].clone();
        self.log.push(format!("saveload: load {}", s.folder));
        self.outcome = Some(Outcome::Load(s));
        self.closed = true;
    }

    /// HandleSaveButton: an existing slot asks (0x637), a new one goes to the name box.
    fn save_button(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(row) = self.selected_row(w)? else { return Ok(()) };
        // The free disk space of SAVES: against 0x640 + 2 units of 16 KiB (saveslots.rs): an
        // new slot that is short gets 0xbe72 with the shortfall in MB, and goes no further.
        // TSL_FREE_DISK_BYTES stands in for the volume's free bytes (headless checks).
        let free = std::env::var("TSL_FREE_DISK_BYTES").ok().and_then(|v| v.parse::<u64>().ok()).or_else(|| saveslots::free_disk_bytes(&self.saves));
        if let Some(free) = free
            && let Some((short, megabytes)) = saveslots::space_shortfall(!self.shown[row].new_slot, free, saveslots::SPACE_EXTRA)
        {
            self.log.push(format!("saveload: {} free of {} needed units short by {short}: {megabytes} MB", free / saveslots::SPACE_UNIT, saveslots::SPACE_NEEDED + saveslots::SPACE_EXTRA));
            return self.message_with(w, saveslots::NOT_ENOUGH_SPACE, Some(megabytes), None);
        }
        if self.shown[row].new_slot {
            // HandleSaveButton opens the name box; the limit of 999 is WriteGame's, once the name is typed
            // (`name_done`).
            self.name_box(w, row)
        } else {
            self.message(w, OVERWRITE, Some(Then::Overwrite(row)))
        }
    }

    /// : the name box, empty for a new slot and with the slot's own name for an
    /// existing one.
    fn name_box(&mut self, w: &mut MemWorld<ResHost>, row: usize) -> Res<()> {
        let text = if self.shown[row].new_slot { Vec::new() } else { self.shown[row].name.clone().into_bytes() };
        let loads: Vec<(&str, u32)> = NAME_LOADS.iter().map(|t| (*t, 1)).collect();
        let p = gui_menu::build_as(w, "savename_p", &loads, &|tag, class| if tag == "EDITBOX" { Class::Editbox } else { class })?;
        for t in ["BTN_OK", "BTN_CANCEL"] {
            if let Some(c) = p.get(t) {
                w.wbits(c + control::FLAGS, control::HIGHLIGHTS, 0)?;
            }
        }
        w.tcall(F_PANEL_CENTER, p.panel, &[])?;
        if let Some(e) = p.get("EDITBOX") {
            w.w16(e + editbox::TEXT + edit_text::MAX_CHARS, NAME_LIMIT as u16)?;
            let at = w.scratch(8)?;
            w.exo_init(at, &text)?;
            w.tcall(F_EDIT_SET_VALUE, e + editbox::TEXT, &[at])?;
        }
        let m = w.manager;
        w.tcall(gui_menu::F_ADD_PANEL, m, &[p.panel, 1, 1])?;
        if let Some(ok) = p.get("BTN_OK") {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, p.panel, &[ok, 0])?;
        }
        w.reset_scratch();
        self.name_shown(w, &p)?;
        self.log.push(format!("saveload: name box for {}", if self.shown[row].new_slot { "a new slot".to_string() } else { self.shown[row].folder.clone() }));
        self.sub = Sub::Name(NameBox { p, text, row });
        Ok(())
    }

    /// CSWGuiSaveNamePanel::virtual method past the panel's own: the edit
    /// box takes the keys, and with no pad in use the GUI manager's mouse is stored and put on the
    /// panel's top left corner: GUI half, the manager's
    /// position and HandleMouseMove. The window's own cursor is not moved.
    fn name_shown(&mut self, w: &mut MemWorld<ResHost>, p: &Panel) -> Res<()> {
        if let Some(e) = p.get("EDITBOX") {
            w.tcall(F_EDIT_TAKE_FOCUS, e, &[])?;
        }
        let m = w.manager;
        let extent = w.rext(p.panel + tsl_gui::obj::panel::EXTENT)?;
        w.tcall(F_STORE_MOUSE, m, &[])?;
        w.wi32(m + tsl_gui::obj::manager::MOUSE_X, extent.left)?;
        w.wi32(m + tsl_gui::obj::manager::MOUSE_Y, extent.top)?;
        w.tcall(F_MANAGER_MOUSE_MOVE, m, &[extent.left as u32, extent.top as u32])?;
        w.reset_scratch();
        self.log.push(format!("saveload: name box: the pointer to ({}, {}), the box's corner", extent.left, extent.top));
        Ok(())
    }

    /// CSWGuiSaveNamePanel::virtual method past the panel's own: the GUI manager's old mouse put
    /// back (RestoreOldMousePosition's GUI half: when one was stored, the position, the stored one cleared to -1 and
    /// HandleMouseMove).
    fn name_hidden(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        use tsl_gui::obj::manager;
        let m = w.manager;
        let (x, y) = (w.ri32(m + manager::STORED_X)?, w.ri32(m + manager::STORED_Y)?);
        if x >= 0 {
            w.wi32(m + manager::MOUSE_X, x)?;
            w.wi32(m + manager::MOUSE_Y, y)?;
            w.wi32(m + manager::STORED_X, -1)?;
            w.wi32(m + manager::STORED_Y, -1)?;
            w.tcall(F_MANAGER_MOUSE_MOVE, m, &[x as u32, y as u32])?;
            w.reset_scratch();
        }
        Ok(())
    }

    /// Characters typed (CSWGuiSaveGameEditBox::virtual method: a printable one is added, 8 and
    /// 0x7f remove the last).
    pub fn typed(&mut self, w: &mut MemWorld<ResHost>, text: &str) -> Res<()> {
        let Sub::Name(n) = &mut self.sub else { return Ok(()) };
        let Some(e) = n.p.get("EDITBOX") else { return Ok(()) };
        let edit = e + editbox::TEXT;
        for ch in text.chars() {
            match ch {
                '\u{8}' | '\u{7f}' => {
                    w.tcall(F_EDIT_REMOVE_LAST, edit, &[])?;
                    n.text.pop();
                }
                c if (0x20..=0xff).contains(&(c as u32)) && c != '\u{7f}' && n.text.len() < NAME_LIMIT => {
                    // AddNewChar takes the character as a C string.
                    let at = w.scratch(2)?;
                    w.write(at, &[c as u8, 0])?;
                    w.tcall(F_EDIT_ADD_CHAR, edit, &[at])?;
                    n.text.push(c as u8);
                }
                _ => {}
            }
            w.reset_scratch();
        }
        Ok(())
    }

    /// -> WriteGame: the slot's number (a new slot's, past 999 the first
    /// free one), the folder "Game{number - 1}" and the typed name go to the save.
    fn name_done(&mut self, w: &mut MemWorld<ResHost>, ok: bool) -> Res<()> {
        let Sub::Name(n) = self.drop_sub(w)? else { return Ok(()) };
        if !ok {
            return Ok(());
        }
        let mut number = self.shown[n.row].number;
        if number > 999 {
            if self.next_free > 999 {
                return self.message(w, MAX_SAVES, None);
            }
            number = self.next_free;
        }
        let folder = saveslots::game_folder(number);
        let name = String::from_utf8_lossy(&n.text).into_owned();
        self.log.push(format!("saveload: save slot {folder} named {name:?}"));
        self.outcome = Some(Outcome::Save { number, folder, name });
        self.closed = true;
        Ok(())
    }

    /// A confirmation answered.
    fn message_done(&mut self, w: &mut MemWorld<ResHost>, ok: bool) -> Res<()> {
        let Sub::Message(m) = self.drop_sub(w)? else { return Ok(()) };
        if self.no_saves {
            self.closed = true;
            return Ok(());
        }
        match (m.then, ok) {
            (Some(Then::Load(row)), true) => self.load_row(row),
            (Some(Then::Overwrite(row)), true) => self.name_box(w, row)?,
            (Some(Then::Delete(row)), true) => self.delete_row(w, row)?,
            _ => {}
        }
        Ok(())
    }

    /// The Delete button: asks (0x638).
    fn delete_button(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(row) = self.selected_row(w)? else { return Ok(()) };
        if !self.shown[row].is_shown() {
            return Ok(());
        }
        self.message(w, DELETE, Some(Then::Delete(row)))
    }

    /// : the folder removed (NukeDirectory) and the list read again, the selection
    /// kept near where it was. The protected save slots are never touched.
    fn delete_row(&mut self, w: &mut MemWorld<ResHost>, row: usize) -> Res<()> {
        let s = self.shown[row].clone();
        if let Some(why) = tsl_world::save::env::forbidden(&s.dir) {
            self.log.push(format!("saveload: won't delete {}: {why}", s.dir.display()));
            return Ok(());
        }
        if s.dir.parent() != Some(self.saves.as_path()) {
            self.log.push(format!("saveload: won't delete {}: not in the saves folder", s.dir.display()));
            return Ok(());
        }
        match std::fs::remove_dir_all(&s.dir) {
            Ok(()) => self.log.push(format!("saveload: deleted {}", s.folder)),
            Err(e) => self.log.push(format!("saveload: couldn't delete {}: {e}", s.folder)),
        }
        let now = (!self.from_menu).then(tsl_world::save::env::filetime_local_now);
        let (all, n, f) = saveslots::list_numbered_at(&self.saves, self.mode == Mode::Save, now);
        (self.all, self.new_number, self.next_free) = (all, n, f);
        self.refresh(w)?;
        let keep = row.min(self.shown.len().saturating_sub(1));
        if !self.shown.is_empty() {
            gui_menu::select(w, self.p.get("LB_GAMES").unwrap_or(0), keep as i32)?;
            self.show_game(w, Some(keep))?;
        }
        Ok(())
    }

    /// and the arrow keys: the next (or previous) PC name.
    fn step_filter(&mut self, w: &mut MemWorld<ResHost>, delta: i32) -> Res<()> {
        let n = self.names.len() as i32;
        if n < 1 {
            return Ok(());
        }
        self.filter = (self.filter as i32 + delta).rem_euclid(n) as usize;
        self.refresh(w)?;
        self.log.push(format!("saveload: filter {} ({} shown)", self.names[self.filter], self.shown.len()));
        Ok(())
    }

    // --- input ---------------------------------------------------------------------------------

    /// CSWGuiSaveLoad::virtual method: back (0x28, 0x2d, 0x2e) closes
    /// left and right (0x2f, 0x35 / 0x30, 0x36) step the PC filter. A box up takes the keys:
    /// accept answers OK, back answers Cancel.
    pub fn event(&mut self, w: &mut MemWorld<ResHost>, event: u32) -> Res<Act> {
        let back = matches!(event, 0x28 | 0x2d | 0x2e | gui_menu::EV_ESCAPE);
        let accept = event == gui_menu::EV_ACCEPT;
        match &self.sub {
            Sub::Message(_) => {
                if accept {
                    self.message_done(w, true)?;
                } else if back {
                    self.message_done(w, false)?;
                }
                return Ok(Act::Done);
            }
            Sub::Name(_) => {
                if accept {
                    self.name_done(w, true)?;
                } else if back {
                    self.name_done(w, false)?;
                }
                return Ok(Act::Done);
            }
            Sub::None => {}
        }
        if back {
            self.closed = true;
            return Ok(Act::Close);
        }
        // Accept on the list does what the Load or Save button does; on a button, its click.
        if accept {
            let active = w.r32(self.p.panel + tsl_gui::obj::panel::ACTIVE)?;
            if active == 0 || Some(active) == self.p.get("LB_GAMES") || self.rows.index_of(active).is_some() {
                self.action(w)?;
            } else {
                self.click(w, active)?;
            }
            return Ok(Act::Done);
        }
        match event {
            0x2f | 0x35 | gui_menu::EV_LEFT => self.step_filter(w, -1)?,
            0x30 | 0x36 | gui_menu::EV_RIGHT => self.step_filter(w, 1)?,
            _ => return Ok(Act::Pass),
        }
        Ok(Act::Done)
    }

    /// The left button released on `c`.
    pub fn click(&mut self, w: &mut MemWorld<ResHost>, c: u32) -> Res<Act> {
        match &self.sub {
            Sub::Message(m) => {
                let (ok, cancel) = (m.ok, m.cancel);
                if c == ok {
                    self.message_done(w, true)?;
                } else if c == cancel {
                    self.message_done(w, false)?;
                }
                return Ok(Act::Done);
            }
            Sub::Name(n) => {
                let (ok, cancel) = (n.p.get("BTN_OK"), n.p.get("BTN_CANCEL"));
                if Some(c) == ok {
                    self.name_done(w, true)?;
                } else if Some(c) == cancel {
                    self.name_done(w, false)?;
                }
                return Ok(Act::Done);
            }
            Sub::None => {}
        }
        match self.p.tag(c).unwrap_or("") {
            "BTN_BACK" => {
                self.closed = true;
                return Ok(Act::Close);
            }
            "BTN_SAVELOAD" => self.action(w)?,
            // The mouse on the list selected the entry under it (the list's own handler).
            "LB_GAMES" => {
                if let Some(row) = self.selected_row(w)? {
                    self.show_game(w, Some(row))?;
                }
            }
            "BTN_DELETE" => self.delete_button(w)?,
            "BTN_FILTER" => self.step_filter(w, 1)?,
            _ => {
                if let Some(i) = self.rows.index_of(c) {
                    let now = std::time::Instant::now();
                    let double_click = self
                        .last_row_click
                        .is_some_and(|(prev, at)| prev == i && now.duration_since(at) <= std::time::Duration::from_millis(450));
                    self.last_row_click = if double_click { None } else { Some((i, now)) };
                    gui_menu::select(w, self.p.get("LB_GAMES").unwrap_or(0), i as i32)?;
                    self.show_game(w, Some(i))?;
                    if double_click {
                        self.action(w)?;
                    }
                }
            }
        }
        Ok(Act::Done)
    }

    /// The mouse on an entry: its details (ShowGame).
    pub fn hover(&mut self, w: &mut MemWorld<ResHost>, c: u32) -> Res<()> {
        if !matches!(self.sub, Sub::None) {
            return Ok(());
        }
        if let Some(i) = self.rows.index_of(c)
            && self.details != Some(i)
        {
            self.show_game(w, Some(i))?;
        }
        Ok(())
    }

    /// Each frame: the details follow the selected entry (the arrow keys move it).
    pub fn frame(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if !matches!(self.sub, Sub::None) {
            return Ok(());
        }
        if let Some(row) = self.selected_row(w)?
            && self.details != Some(row)
        {
            self.show_game(w, Some(row))?;
        }
        Ok(())
    }

    /// The Delete button pressed (the tests').
    #[cfg(test)]
    pub fn press_delete(&mut self, w: &mut MemWorld<ResHost>) -> Result<(), String> {
        self.delete_button(w).map_err(|e| e.to_string())
    }

    /// A message box or the name box is up.
    pub fn box_up(&self) -> bool {
        !matches!(self.sub, Sub::None)
    }

    /// The name box is up (the keyboard is the edit box's: Backspace deletes a character).
    pub fn editing(&self) -> bool {
        matches!(self.sub, Sub::Name(_))
    }

    /// The headless drive's pick: the row whose folder is `slot` (or whose number is), selected
    /// and shown, as the mouse on it would. A new slot is `new`.
    pub fn pick(&mut self, w: &mut MemWorld<ResHost>, slot: &str) -> Result<(), String> {
        let stop = |e: tsl_gui::world::Stop| e.to_string();
        let row = if slot == "new" {
            self.shown.iter().position(|s| s.new_slot)
        } else {
            let number = slot.parse::<u32>().ok();
            self.shown.iter().position(|s| !s.new_slot && (s.folder.eq_ignore_ascii_case(slot) || number == Some(s.number) || s.folder.to_ascii_lowercase().ends_with(&format!(" - {}", slot.to_ascii_lowercase()))))
        };
        let row = row.ok_or_else(|| format!("no slot {slot:?} in the list ({})", self.shown.iter().map(|s| s.folder.as_str()).collect::<Vec<_>>().join(", ")))?;
        gui_menu::select(w, self.p.get("LB_GAMES").unwrap_or(0), row as i32).map_err(stop)?;
        self.show_game(w, Some(row)).map_err(stop)
    }

    /// The Load or Save button pressed (the drive's).
    pub fn press(&mut self, w: &mut MemWorld<ResHost>) -> Result<(), String> {
        self.action(w).map_err(|e| e.to_string())
    }

    /// The entries' texts as drawn (for the tests).
    #[cfg(test)]
    pub fn row_texts(&self, w: &mut MemWorld<ResHost>) -> Vec<String> {
        self.rows.rows.iter().take(self.shown.len()).map(|&r| gui_menu::text_of(w, Class::Button, r)).collect()
    }
}

// --- as a screen of the in-game menu --------------------------------------------------------------

/// The screen opened modally over the in-game menu: its log lines and its pick go to the menu.
pub struct InMenu {
    pub s: SaveLoad,
}

impl InMenu {
    fn flush(&mut self, cx: &mut Ctx) {
        cx.log.append(&mut self.s.log);
        if let Some(o) = self.s.take_outcome() {
            cx.requests.push(match o {
                Outcome::Load(slot) => Request::Load { dir: slot.dir, folder: slot.folder },
                Outcome::Save { number, folder, name } => Request::Save { number, folder, name },
            });
        }
    }
}

impl Screen for InMenu {
    fn panel(&self) -> &Panel {
        self.s.panel()
    }

    fn panels(&self) -> Vec<u32> {
        self.s.panels()
    }

    fn controls(&self) -> Vec<(String, Class, u32)> {
        self.s.controls()
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.s.opened(w)?;
        self.flush(cx);
        Ok(())
    }

    fn update(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.s.frame(w)?;
        self.flush(cx);
        Ok(())
    }

    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        let a = self.s.event(w, event)?;
        self.flush(cx);
        Ok(if self.s.closed { Act::Close } else { a })
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        let a = self.s.click(w, c)?;
        self.flush(cx);
        Ok(if self.s.closed { Act::Close } else { a })
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<()> {
        self.s.hover(w, c)?;
        self.flush(cx);
        Ok(())
    }

    fn typed(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut Ctx, text: &str) -> Res<()> {
        self.s.typed(w, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBRARY: &str = match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" };

    /// The GUI's world over the install (None without it).
    fn world() -> Option<MemWorld<ResHost>> {
        let game = tsl_render::steam_install()?;
        Some(crate::gui::Gui::world(&game, None, 1280, 720).expect("the GUI's world"))
    }

    /// A scratch saves folder under the build's target folder, with the numbered slots given
    /// (a savenfo.res from the test library and a stub SAVEGAME.sav: enough to be listed).
    fn scratch(name: &str, slots: &[&str]) -> Option<PathBuf> {
        let from = Path::new(LIBRARY).join("201TEL").join("savenfo.res");
        let nfo = std::fs::read(&from).ok()?;
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target").join("saveload-tests").join(name);
        let _ = std::fs::remove_dir_all(&dir);
        for s in slots {
            let d = dir.join(s);
            std::fs::create_dir_all(&d).ok()?;
            std::fs::write(d.join("savenfo.res"), &nfo).ok()?;
            std::fs::write(d.join("SAVEGAME.sav"), b"stub").ok()?;
        }
        Some(dir)
    }

    fn said(log: &[String], needle: &str) -> bool {
        log.iter().any(|l| l.contains(needle))
    }

    /// The test library listed through the screen as the main menu's Load Game lists it: every
    /// folder (the library's are named by module, so each is slot 0, a quick save), newest
    /// first, each row's text the game's ("Quick Save" and the date), the details of 201TEL's
    /// entry its area's two lines, its party's portraits and its time (242:18).
    #[test]
    fn the_test_library_is_listed_newest_first_with_its_areas_and_times() {
        let Some(mut w) = world() else { return };
        let library = Path::new(LIBRARY);
        if !library.is_dir() {
            return;
        }
        let mut s = SaveLoad::new(&mut w, Mode::Load, library, true, "").expect("the screen");
        s.opened(&mut w).expect("filled");
        let folders = std::fs::read_dir(library).unwrap().filter_map(|e| e.ok()).filter(|e| e.path().join("SAVEGAME.sav").is_file()).count();
        assert_eq!(s.slots().len(), folders, "every folder with a SAVEGAME.sav is a row");
        // Newest first: the timestamps never rise down the list.
        let stamps: Vec<u64> = s.slots().iter().map(|r| r.timestamp).collect();
        assert!(stamps.windows(2).all(|p| p[0] >= p[1]), "newest first: {stamps:?}");
        assert!(s.slots().iter().all(|r| r.number == 0), "the library's folders have no slot number: quick saves");
        // The rows' texts as the game's makes them.
        let texts = s.row_texts(&mut w);
        assert!(texts.iter().all(|t| t.starts_with("Quick Save")), "{texts:?}");
        assert!(texts.iter().any(|t| t.contains("Oct 17, 2026 - 15:03:51")), "201TEL's date in {texts:?}");
        // 201TEL's details: the area cut at its dash, the time, the portraits.
        let row = s.slots().iter().position(|r| r.folder == "201TEL").expect("201TEL is listed");
        s.log.clear();
        s.show_game(&mut w, Some(row)).expect("shown");
        // ShowGame keeps the space before the dash on the first line (it tests the dash itself: saveslots.rs
        // `area_lines`).
        assert!(said(&s.log, "Citadel Station  / Dock Module"), "{:?}", s.log);
        assert!(said(&s.log, "po_pfhc06 po_patton po_pmira"), "{:?}", s.log);
        assert!(said(&s.log, "Time: 242H 18M"), "{:?}", s.log);
        let p = s.panel();
        assert_eq!(gui_menu::text_of(&mut w, Class::Label, p.get("LBL_PLANETNAME").unwrap()), "Citadel Station ");
        assert_eq!(gui_menu::text_of(&mut w, Class::Label, p.get("LBL_AREANAME").unwrap()), "Dock Module");
        assert_eq!(gui_menu::text_of(&mut w, Class::Label, p.get("LBL_TIMEPLAYED").unwrap()), "Time: 242H 18M");
        assert_eq!(gui_menu::text_of(&mut w, Class::Label, p.get("LBL_PCNAME").unwrap()), "Meetra Surik");
        // The areas as listed.
        let areas: Vec<&str> = s.slots().iter().map(|r| r.area.as_str()).collect();
        assert!(areas.contains(&"Telos - Restoration Zone") && areas.contains(&"Korriban - Valley of Dark Lords"), "{areas:?}");
    }

    /// Picking a row in load mode loads it: a confirmation from the game (0x7d9b) first, then the
    /// outcome; from the main menu without it.
    #[test]
    fn load_asks_in_game_and_loads_from_the_main_menu() {
        let Some(mut w) = world() else { return };
        let Some(dir) = scratch("load", &["000003 - Game2", "000005 - Game4"]) else { return };
        let mut s = SaveLoad::new(&mut w, Mode::Load, &dir, false, "Meetra Surik").expect("the screen");
        s.opened(&mut w).expect("filled");
        assert_eq!(s.slots().len(), 2);
        s.pick(&mut w, "5").expect("slot 5");
        s.press(&mut w).expect("Load");
        assert!(s.box_up() && s.take_outcome().is_none(), "the confirmation first");
        assert!(said(&s.log, "The current game will not be saved. Continue with load?"));
        s.event(&mut w, gui_menu::EV_ACCEPT).expect("OK");
        match s.take_outcome() {
            Some(Outcome::Load(slot)) => assert_eq!(slot.folder, "000005 - Game4"),
            other => panic!("expected the load, got {other:?}"),
        }
        // From the main menu: no question.
        let mut s = SaveLoad::new(&mut w, Mode::Load, &dir, true, "").expect("the screen");
        s.opened(&mut w).expect("filled");
        s.pick(&mut w, "3").expect("slot 3");
        s.press(&mut w).expect("Load");
        assert!(!s.box_up(), "no confirmation from the main menu");
        assert!(matches!(s.take_outcome(), Some(Outcome::Load(slot)) if slot.folder == "000003 - Game2"));
    }

    /// Save mode lists the numbered slots with a New Slot first (no QUICKSAVE or AUTOSAVE);
    /// a new slot goes through the name box (16 characters at most) to "Game{n - 1}", an
    /// existing one asks first; Delete asks and won't touch a memorial save.
    #[test]
    fn save_names_the_slot_game_n_minus_one_and_delete_spares_the_protected_slots() {
        let Some(mut w) = world() else { return };
        let Some(dir) = scratch("save", &["000000 - QUICKSAVE", "000001 - AUTOSAVE", "000002 - Game1", "000003 - Game2"]) else { return };
        let mut s = SaveLoad::new(&mut w, Mode::Save, &dir, false, "Meetra Surik").expect("the screen");
        s.opened(&mut w).expect("filled");
        // The new slot first, then the two numbered ones.
        let rows: Vec<(u32, bool)> = s.slots().iter().map(|r| (r.number, r.new_slot)).collect();
        assert_eq!(rows.len(), 3, "New Slot, 2 and 3: {rows:?}");
        assert!(rows[0].1 && rows[0].0 == 4, "the new slot takes the next number: {rows:?}");
        assert!(rows.iter().all(|r| r.0 > 1), "no QUICKSAVE or AUTOSAVE in save mode: {rows:?}");
        // A new slot: the name box, typed text cut at 16 characters.
        s.pick(&mut w, "new").expect("the new slot");
        s.press(&mut w).expect("Save");
        assert!(s.editing());
        s.typed(&mut w, "A name that is much too long").expect("typed");
        s.typed(&mut w, "\u{8}").expect("backspace");
        s.event(&mut w, gui_menu::EV_ACCEPT).expect("OK");
        match s.take_outcome() {
            Some(Outcome::Save { number, folder, name }) => {
                assert_eq!((number, folder.as_str()), (4, "000004 - Game3"));
                assert_eq!(name, "A name that is ", "16 characters, the last one deleted: {name:?}");
            }
            other => panic!("expected the save, got {other:?}"),
        }
        // An existing slot asks before the name box.
        let mut s = SaveLoad::new(&mut w, Mode::Save, &dir, false, "Meetra Surik").expect("the screen");
        s.opened(&mut w).expect("filled");
        s.pick(&mut w, "3").expect("slot 3");
        s.press(&mut w).expect("Save");
        assert!(s.box_up() && !s.editing(), "the overwrite question");
        assert!(said(&s.log, "Are you sure you want to overwrite the save game?"));
        s.event(&mut w, gui_menu::EV_ACCEPT).expect("OK");
        assert!(s.editing(), "then the name box");
        s.event(&mut w, 0x28).expect("Cancel");
        assert!(s.take_outcome().is_none());
        // Delete: asked, and the memorial slot (Game1) is refused.
        s.pick(&mut w, "2").expect("slot 2");
        s.log.clear();
        s.press_delete(&mut w).expect("Delete");
        assert!(said(&s.log, "Are you sure you want to delete the save game?"), "{:?}", s.log);
        s.event(&mut w, gui_menu::EV_ACCEPT).expect("OK");
        assert!(said(&s.log, "won't delete") && said(&s.log, "a memorial save"), "{:?}", s.log);
        assert!(dir.join("000002 - Game1").is_dir(), "the memorial slot is still there");
        // Slot 3 may go.
        s.pick(&mut w, "3").expect("slot 3");
        s.press_delete(&mut w).expect("Delete");
        s.event(&mut w, gui_menu::EV_ACCEPT).expect("OK");
        assert!(!dir.join("000003 - Game2").exists(), "{:?}", s.log);
        assert!(dir.join("000002 - Game1").is_dir());
    }

    /// A scratch saves folder whose slots' savenfo.res (201TEL's) carry the CHEATUSED and PCNAME given.
    fn scratch_with(name: &str, slots: &[(&str, u8, &str)]) -> Option<PathBuf> {
        use tsl_formats::gff::{Gff, Value};
        let from = Path::new(LIBRARY).join("201TEL").join("savenfo.res");
        let mut nfo = Gff::parse(&std::fs::read(&from).ok()?).ok()?;
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target").join("saveload-tests").join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).ok()?;
        for (folder, cheat, pc) in slots {
            nfo.root.set("CHEATUSED", Value::Byte(*cheat));
            nfo.root.set("PCNAME", Value::String(pc.to_string()));
            let d = dir.join(folder);
            std::fs::create_dir_all(&d).ok()?;
            std::fs::write(d.join("savenfo.res"), nfo.write()).ok()?;
            std::fs::write(d.join("SAVEGAME.sav"), b"stub").ok()?;
        }
        Some(dir)
    }

    fn colour_at(w: &mut MemWorld<ResHost>, at: u32) -> [f32; 3] {
        std::array::from_fn(|k| w.rf32(at + 4 * k as u32).unwrap())
    }

    #[test]
    fn the_entries_and_buttons_take_expected_colours() {
        use tsl_render::gui_colours::{DARK, GREY, NORMAL, YELLOW};
        let Some(mut w) = world() else { return };
        let Some(dir) = scratch_with("colours", &[("000003 - Game2", 2, "Meetra Surik"), ("000004 - Game3", 1, "Meetra Surik")]) else { return };
        let mut s = SaveLoad::new(&mut w, Mode::Save, &dir, false, "Meetra Surik").expect("the screen");
        s.opened(&mut w).expect("filled");
        let params = |s: &SaveLoad, i: usize| gui_menu::text_params(Class::Button, s.rows.rows[i]);
        for (i, slot) in s.slots().to_vec().iter().enumerate() {
            let c = colour_at(&mut w, params(&s, i) + tsl_gui::obj::text::P_DEFAULT_COLOR);
            if slot.flags & saveslots::MODDED != 0 {
                assert_eq!(c, GREY, "the modded save {} greyed", slot.folder);
            } else {
                assert_ne!(c, GREY, "{} not greyed", slot.folder);
            }
        }
        let texts = s.row_texts(&mut w);
        assert!(texts.iter().any(|t| t.starts_with("[Modded] ")), "{texts:?}");
        // The new slot (row 0): Delete dark over grey.
        let delete = s.panel().get("BTN_DELETE").unwrap();
        s.show_game(&mut w, Some(0)).expect("the new slot");
        assert_eq!(colour_at(&mut w, gui_menu::text_params(Class::Button, delete) + tsl_gui::obj::text::P_DEFAULT_COLOR), DARK);
        assert_eq!(colour_at(&mut w, delete + tsl_gui::obj::button::BORDER + tsl_gui::obj::border::COLOR), GREY);
        // The save that used a cheat: "Cheat Used" in yellow; Delete normal over dark.
        let row = s.slots().iter().position(|r| r.flags & saveslots::CHEATED != 0).expect("the cheat's row");
        s.show_game(&mut w, Some(row)).expect("shown");
        let shot = s.panel().get("LBL_SCREENSHOT").unwrap();
        assert_eq!(gui_menu::text_of(&mut w, Class::Label, shot), "Cheat Used");
        assert_eq!(colour_at(&mut w, gui_menu::text_params(Class::Label, shot) + tsl_gui::obj::text::P_COLOR), YELLOW);
        assert_eq!(colour_at(&mut w, gui_menu::text_params(Class::Button, delete) + tsl_gui::obj::text::P_DEFAULT_COLOR), NORMAL);
        assert_eq!(colour_at(&mut w, delete + tsl_gui::obj::button::BORDER + tsl_gui::obj::border::COLOR), DARK);
    }

    /// from the game: the party table's PC name inserted first when no save has it, so the list shows the
    /// player's own saves (none here: the new slot alone), not another character's.
    #[test]
    fn the_filter_starts_on_the_player_even_without_saves_of_theirs() {
        let Some(mut w) = world() else { return };
        let Some(dir) = scratch_with("filter", &[("000003 - Game2", 0, "Meetra Surik"), ("000004 - Game3", 0, "Atton Rand")]) else { return };
        let mut s = SaveLoad::new(&mut w, Mode::Save, &dir, false, "Bao-Dur").expect("the screen");
        s.opened(&mut w).expect("filled");
        assert_eq!(s.names.first().map(String::as_str), Some("Bao-Dur"), "{:?}", s.names);
        assert_eq!(s.filter, 0);
        assert!(s.slots().len() == 1 && s.slots()[0].new_slot, "the new slot alone: {:?}", s.slots().iter().map(|r| &r.folder).collect::<Vec<_>>());
        // With saves of theirs the filter goes to the name.
        let mut s = SaveLoad::new(&mut w, Mode::Save, &dir, false, "Atton Rand").expect("the screen");
        s.opened(&mut w).expect("filled");
        assert_eq!(s.names.get(s.filter).map(String::as_str), Some("Atton Rand"));
        assert_eq!(s.slots().len(), 2, "the new slot and Atton's save");
    }

    /// in load mode with no saves: the screen closes and "You have no Saved Games." (0xa5fb) is up in its
    /// place; answered, the screen is closed.
    #[test]
    fn a_load_screen_without_saves_closes_with_the_games_box() {
        let Some(mut w) = world() else { return };
        let Some(dir) = scratch_with("empty", &[]) else { return };
        let mut s = SaveLoad::new(&mut w, Mode::Load, &dir, true, "").expect("the screen");
        s.opened(&mut w).expect("filled");
        assert!(s.no_saves() && s.box_up(), "{:?}", s.log);
        assert!(said(&s.log, "You have no Saved Games."), "{:?}", s.log);
        assert!(!s.panels().contains(&s.panel().panel), "the screen's own panel is gone");
        s.event(&mut w, gui_menu::EV_ACCEPT).expect("OK");
        assert!(s.closed && s.take_outcome().is_none());
        // From the game the menu takes the box over.
        let mut s = SaveLoad::new(&mut w, Mode::Load, &dir, false, "Meetra Surik").expect("the screen");
        s.opened(&mut w).expect("filled");
        let text = s.take_no_saves(&mut w).expect("taken").expect("the box's text");
        assert_eq!(text, b"You have no Saved Games.");
        assert!(s.closed && !s.box_up() && s.panels().is_empty());
    }
}
