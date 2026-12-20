//! The tutorial window a script's ShowTutorialWindow asks for, as the game's client shows it: the in-game GUI's
//! tutorial box (CGuiInGame, a CSWGuiTutorialBox: gui_tutorial.rs has its standalone state and page reader, this is
//! the host that puts it on the screen in `--play`).
//!
//! the game's order, each step by its function:
//!
//! The text is the talk table's string of the row's Message_PCn (CSWGuiTutorialBox::virtual method :
//! GetSimpleString, ParseStr, virtual method), in the box's base font fnt_d16x16; the OK
//! button reads 0x96df ("Continue") while a further page exists, else 0x62c ("OK"); the icon is the row's Icon unless
//! it names a controller button.

use tsl_render::message_box::{self as mb, MessageBox};

use crate::gui_tutorial::{self, BoxEffect, BoxWorld, Callback, Tutorial2da, TutorialBox};

/// The invalid object id passes for the box's two ids.
pub const INVALID: u32 = 0x7f00_0000;
pub const BASE_FONT: &str = "fnt_d16x16";

/// : the row's seen bit in the in-game GUI's 0x21 bytes (rows past the bytes read as clear).
pub fn seen(bits: &[u8], row: u8) -> bool {
    bits.get(usize::from(row >> 3)).is_some_and(|b| b & (1 << (row & 7)) != 0)
}

/// : the row's seen bit set (the bytes grown to 0x21 when they are shorter).
pub fn mark_seen(bits: &mut Vec<u8>, row: u8) {
    if bits.len() < 0x21 {
        bits.resize(0x21, 0);
    }
    bits[usize::from(row >> 3)] |= 1 << (row & 7);
}

/// What the screen does for the window, in the game's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// AddPanel(box, 1, 1): the panel built from what the box shows and put on the screen.
    Add,
    /// The page changed while the panel is up: built again in place.
    Refresh,
    /// The panel taken off (setToDestroy_, PopModalPanel, the manager's removal).
    Remove,
    /// CClientExoApp::SetPausedByCombat(on, 2, 0).
    Pause(bool),
    /// CSWGuiManager::PlayGuiSound(row).
    Sound(u32),
    /// One line for the log: what happened and why.
    Note(String),
    /// What the box's callback asks the client to do once it is answered (the deferred act of a client's own ask:
    /// the bash of, the attack of row, the item use of ).
    Callback(gui_tutorial::Act),
}

thread_local! {
    /// The client's own asks made by a screen or a flow since the frame last took them (row, the three ids, who).
    static CLIENT_ASKS: std::cell::RefCell<Vec<(u8, [u32; 3], &'static str)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// from a screen or a client flow: kept for the client frame, which runs on it
/// with the in-game GUI's state (play_ui/presentation.rs). A flow that needs the answer at once asks `would_take` first.
pub fn queue_ask(row: u8, ids: [u32; 3], who: &'static str) {
    CLIENT_ASKS.with(|q| q.borrow_mut().push((row, ids, who)));
}

/// The client's own asks since the last call.
pub fn take_asks() -> Vec<(u8, [u32; 3], &'static str)> {
    CLIENT_ASKS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

#[derive(Clone, Default)]
pub struct Gate {
    pub option: bool,
    pub bits: Vec<u8>,
    pub dialog_state: u32,
    pub table: Option<std::rc::Rc<tsl_world::c2da::C2da>>,
}

impl Gate {
    /// answer for `row`: (the option, the row not seen, no conversation, a Message_PC0 cell)
    /// and (the row's first page has text). None for an unreadable tutorial.2da (nothing is shown).
    pub fn answer(&self, row: u8) -> Result<(), String> {
        let Some(table) = self.table.as_deref() else { return Err("tutorial.2da is not readable".to_string()) };
        let table = Table(table);
        if !self.option {
            Err("the client option Tutorial Popups is off".to_string())
        } else if seen(&self.bits, row) {
            Err("the row was shown before".to_string())
        } else if self.dialog_state != 0 {
            Err(format!("a conversation is up (state {})", self.dialog_state))
        } else if !gui_tutorial::row_has_message(&table, row) {
            Err("tutorial.2da's row has no Message_PC0".to_string())
        } else {
            Ok(())
        }
    }
}

/// The tutorial box and the client's slot for the row the next frame shows.
#[derive(Clone, Debug)]
pub struct TutorialWindow {
    pub tbox: TutorialBox,
    pub mbox: MessageBox,
    /// The callback set (SetCallback(box, fn, 0)): None before any row was read.
    pub callback: Option<Callback>,
    /// What the box shows: the page's strref, the OK button's strref and the icon.
    pub text: u32,
    pub ok_text: u32,
    pub icon: Option<String>,
    pub pending: u8,
    pub pending_ids: [u32; 3],
    /// The box is in the GUI manager (IsCached).
    pub up: bool,
}

impl Default for TutorialWindow {
    fn default() -> TutorialWindow {
        TutorialWindow {
            tbox: gui_tutorial::tutorial_box(),
            mbox: MessageBox::default(),
            callback: None,
            text: 0,
            ok_text: mb::OK_STRREF,
            icon: None,
            pending: 0xff,
            pending_ids: [0; 3],
            up: false,
        }
    }
}

/// What the box reads of the client when it is added and answered: GetPausedByCombat and which ids are objects there
/// (a script's call passes OBJECT_INVALID for both, so none is).
pub struct Client {
    pub paused: bool,
}

impl BoxWorld for Client {
    fn paused_by_combat(&self) -> u32 {
        u32::from(self.paused)
    }
    fn creature(&self, _id: u32) -> bool {
        false
    }
    fn placeable(&self, _id: u32) -> bool {
        false
    }
    fn door(&self, _id: u32) -> bool {
        false
    }
}

impl TutorialWindow {
    pub fn shown_icon(&self) -> Option<&str> {
        self.icon.as_deref().filter(|_| self.mbox.shown().icon)
    }

    /// The page's effects on what the box shows.
    fn take_effects(&mut self, fx: Vec<BoxEffect>, acts: &mut Vec<Act>) {
        let mut changed = false;
        for e in fx {
            match e {
                BoxEffect::ConfirmText(s) => {
                    self.ok_text = s;
                    changed = true;
                }
                BoxEffect::Icon(name) => {
                    self.mbox.set_icon(!name.is_empty());
                    self.icon = Some(name);
                    changed = true;
                }
                BoxEffect::AllowCancel(on) => {
                    self.mbox.set_allow_cancel(u32::from(on));
                }
                BoxEffect::ShowText(s) => {
                    self.text = s;
                    changed = true;
                }
                BoxEffect::SetCallback(c) => {
                    // SetCallback(box, fn, 0): the target is the box itself.
                    self.callback = Some(c);
                    self.mbox.set_callback(1, c as u32 + 1, 0);
                }
                BoxEffect::PausedByCombat(on) => acts.push(Act::Pause(on)),
                BoxEffect::Act(a) => acts.push(Act::Callback(a)),
            }
        }
        if changed && self.up {
            acts.push(Act::Refresh);
        }
    }

    pub fn ask(&mut self, number: i32, ids: [u32; 3], option: bool, bits: &[u8], dialog_state: u32, table: &dyn Tutorial2da) -> (bool, Vec<Act>) {
        let row = number as u8;
        let mut acts = Vec::new();
        let refused = if !option {
            Some("the client option Tutorial Popups is off".to_string())
        } else if seen(bits, row) {
            Some("the row was shown before".to_string())
        } else if dialog_state != 0 {
            Some(format!("a conversation is up"))
        } else if !gui_tutorial::row_has_message(table, row) {
            Some("tutorial.2da's row has no Message_PC0".to_string())
        } else {
            None
        };
        if let Some(why) = refused {
            acts.push(Act::Note(format!("ShowTutorialWindow({number}): row {row} not shown: {why}")));
            return (false, acts);
        }
        // : on the box.
        let mut fx = Vec::new();
        let read = self.tbox.set_kind(row, table, &mut fx);
        self.take_effects(fx, &mut acts);
        if !read {
            acts.push(Act::Note(format!("ShowTutorialWindow({number}): row {row} not shown: its first page has no text")));
            return (false, acts);
        }
        self.pending = row;
        self.pending_ids = ids;
        acts.push(Act::Note(format!(
            "ShowTutorialWindow({number}): row {row} taken: page Message_PC0 = {}, the OK button {:#x}, icon {}; shown at the next frame",
            self.text,
            self.ok_text,
            self.shown_icon().unwrap_or("none")
        )));
        (true, acts)
    }

    pub fn frame(&mut self, option: bool, bits: &mut Vec<u8>, paused: bool) -> Vec<Act> {
        let mut acts = Vec::new();
        if self.pending == 0xff {
            return acts;
        }
        let row = self.pending;
        let [a, b, c] = self.pending_ids;
        self.pending = 0xff;
        if !option || seen(bits, row) {
            acts.push(Act::Note(format!("tutorial window: row {row} not shown at the frame: {}", if option { "seen already" } else { "the option is off" })));
            return acts;
        }
        mark_seen(bits, row);
        self.tbox.set_up(a, b, c);
        if self.up {
            acts.push(Act::Note(format!("tutorial window: row {row} marked seen; the box is up already (IsCached), so its page was changed in place")));
            return acts;
        }
        self.up = true;
        acts.push(Act::Add);
        // virtual method: CSWGuiMessageBox's, then.
        let mut fx = Vec::new();
        self.tbox.added(&Client { paused }, &mut fx);
        self.take_effects(fx, &mut acts);
        acts.push(Act::Note(format!(
            "tutorial window: row {row} shown{}",
            if paused { "the game was paused already" } else { "the pause asked for (SetPausedByCombat(1, 2, 0))" }
        )));
        acts
    }

    /// An input event for the box up, its callback asking
    /// `world` which of its ids are objects (CClientExoApp::GetCreatureByGameObjectID and the placeable's and door's
    /// lookups; a script's window passes OBJECT_INVALID for them, so `world` finds none of them).
    pub fn input_in(&mut self, event: u32, table: &dyn Tutorial2da, world: &dyn BoxWorld) -> Vec<Act> {
        let mut acts = Vec::new();
        if !self.up {
            return acts;
        }
        let mut fx = Vec::new();
        if self.tbox.key(event, true, table, &mut fx) {
            self.take_effects(fx, &mut acts);
            acts.push(Act::Note(format!("tutorial window: event {event:#x} read the next page: {}", self.text)));
            return acts;
        }
        let out = self.mbox.input(event, 1);
        if out.is_empty() {
            // CSWGuiPanel::HandleInputEvent: accept goes to the active control, OK, whose handler sends 0x1f6.
            if event == 0x27 {
                return self.input_in(mb::EV_OK_BUTTON, table, world);
            }
            acts.push(Act::Note(format!("tutorial window: event {event:#x} does nothing on the box (not one of its events)")));
            return acts;
        }
        let mut released = false;
        for e in out {
            match e {
                mb::Effect::PlayGuiSound(row) => acts.push(Act::Sound(row)),
                mb::Effect::Callback { .. } => {
                    if let Some(cb) = self.callback {
                        let mut fx = Vec::new();
                        self.tbox.run_callback(cb, world, &mut fx);
                        released |= fx.contains(&BoxEffect::PausedByCombat(false));
                        self.take_effects(fx, &mut acts);
                    }
                }
                mb::Effect::PopModal => {
                    self.up = false;
                    acts.push(Act::Remove);
                }
                _ => {}
            }
        }
        // virtual method when the manager takes the panel off: the callback forgotten.
        let removed = self.mbox.panel_removed();
        let _ = removed;
        acts.push(Act::Note(format!(
            "tutorial window: answered OK by event {event:#x} (CSWGuiMessageBox::virtual method); the callback {:?}{}",
            self.callback,
            if released { " let the pause go" } else { " left the pause as it was (the box did not take it)" }
        )));
        acts
    }
}

/// tutorial.2da read as the box reads it (C2DA::GetINTEntry / GetCExoStringEntry: a cell that is not there is None).
pub struct Table<'a>(pub &'a tsl_world::c2da::C2da);

impl Tutorial2da for Table<'_> {
    fn int(&self, row: u8, column: &str) -> Option<i32> {
        match self.0.int_entry(i32::from(row), column.as_bytes()) {
            (Some(v), true) => Some(v),
            _ => None,
        }
    }
    fn string(&self, row: u8, column: &str) -> Option<String> {
        match self.0.string_entry(i32::from(row), column.as_bytes()) {
            (v, true) => Some(v.iter().map(|&b| b as char).collect()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tutorial.2da of (row, Message_PCn cells, icon).
    struct T(Vec<(u8, Vec<i32>, Option<&'static str>)>);

    impl Tutorial2da for T {
        fn int(&self, row: u8, column: &str) -> Option<i32> {
            let page: usize = column.strip_prefix("Message_PC")?.parse().ok()?;
            self.0.iter().find(|r| r.0 == row)?.1.get(page).copied()
        }
        fn string(&self, row: u8, column: &str) -> Option<String> {
            (column == "Icon").then(|| self.0.iter().find(|r| r.0 == row)?.2.map(str::to_string)).flatten()
        }
    }

    /// Peragus's rows as the install has them: 50 Kolto_Tank_Hint (48228, no icon), 43 Bash_Plasma_Torch (48221,
    /// i_attack), 40 Return_To_Base (three pages).
    fn table() -> T {
        T(vec![(50, vec![48228], None), (43, vec![48221], Some("i_attack")), (40, vec![42622, 42623, 42624], None), (7, vec![49015], Some("uibut_Start"))])
    }

    /// four conditions, in its order, each refusing with nothing kept.
    #[test]
    fn a_call_is_refused_by_the_option_the_seen_bit_a_conversation_or_an_empty_row() {
        let t = table();
        let mut w = TutorialWindow::default();
        assert!(!w.ask(50, [INVALID, INVALID, 0], false, &[], 0, &t).0);
        let mut bits = Vec::new();
        mark_seen(&mut bits, 50);
        assert!(!w.ask(50, [INVALID, INVALID, 0], true, &bits, 0, &t).0);
        assert!(!w.ask(50, [INVALID, INVALID, 0], true, &[], 1, &t).0);
        assert!(!w.ask(51, [INVALID, INVALID, 0], true, &[], 0, &t).0);
        assert_eq!(w.pending, 0xff);
        // Nothing reached : the box was not set to any row.
        assert_eq!(w.tbox.kind(), 0xff);
    }

    /// : the row's first page read at the call (the text, the OK text "OK" for a last page, no icon), the
    /// row kept for the frame; at the frame: the seen bit, the panel added and the pause taken.
    #[test]
    fn a_call_is_shown_at_the_next_frame_and_pauses() {
        let t = table();
        let mut w = TutorialWindow::default();
        let (taken, _) = w.ask(50, [INVALID, INVALID, 0], true, &[], 0, &t);
        assert!(taken);
        assert_eq!((w.pending, w.text, w.ok_text, w.icon.clone(), w.callback), (50, 48228, gui_tutorial::OK, None, Some(Callback::Release)));
        assert!(!w.up, "nothing is shown before the frame");
        let mut bits = Vec::new();
        let acts = w.frame(true, &mut bits, false);
        assert!(seen(&bits, 50) && bits.len() == 0x21);
        assert_eq!(acts[..2], [Act::Add, Act::Pause(true)]);
        assert!(w.up);
        assert_eq!(w.pending, 0xff);
        // The low byte of the int is the row (306 = 0x132 is row 50).
        let mut w = TutorialWindow::default();
        assert!(w.ask(306, [INVALID, INVALID, 0], true, &[], 0, &t).0);
        assert_eq!(w.pending, 50);
    }

    /// : a game paused already is not paused again, and the release lets nothing go.
    #[test]
    fn a_paused_game_is_left_as_it_was() {
        let t = table();
        let mut w = TutorialWindow::default();
        w.ask(50, [INVALID, INVALID, 0], true, &[], 0, &t);
        let acts = w.frame(true, &mut Vec::new(), true);
        assert!(!acts.contains(&Act::Pause(true)));
        let acts = w.input_in(0x27, &t, &Client { paused: true });
        assert!(!acts.contains(&Act::Pause(false)));
        assert!(acts.contains(&Act::Remove));
    }

    /// Enter on a one-page row: 0x27 reads no page, the message box leaves it to the panel, the OK button's handler sends
    /// 0x1f6, which reads no page either and answers OK: the panel goes, the sound 0, the default callback lets the pause
    /// go. The page counter went up on each read.
    #[test]
    fn enter_closes_a_one_page_window_and_lets_the_pause_go() {
        let t = table();
        let mut w = TutorialWindow::default();
        w.ask(50, [INVALID, INVALID, 0], true, &[], 0, &t);
        w.frame(true, &mut Vec::new(), false);
        let acts = w.input_in(0x27, &t, &Client { paused: false });
        let kinds: Vec<&Act> = acts.iter().filter(|a| !matches!(a, Act::Note(_))).collect();
        assert_eq!(kinds, [&Act::Remove, &Act::Sound(0), &Act::Pause(false)]);
        assert!(!w.up);
        assert_eq!(w.tbox.page(), 3);
        // Escape (back, 0x28) and the OK button close it the same way: no Cancel is allowed.
        for event in [0x28, mb::EV_OK_BUTTON, 0x2e] {
            let mut w = TutorialWindow::default();
            w.ask(50, [INVALID, INVALID, 0], true, &[], 0, &t);
            w.frame(true, &mut Vec::new(), false);
            assert!(w.input_in(event, &t, &Client { paused: false }).contains(&Act::Remove), "{event:#x}");
        }
        // A key that is none of its events does nothing.
        let mut w = TutorialWindow::default();
        w.ask(50, [INVALID, INVALID, 0], true, &[], 0, &t);
        w.frame(true, &mut Vec::new(), false);
        assert!(!w.input_in(0x31, &t, &Client { paused: false }).iter().any(|a| !matches!(a, Act::Note(_))));
        assert!(w.up);
    }

    /// A row of three pages: "Continue" on the first two, each key reads the next page in place; "OK" on the last; the
    /// key after the last closes it.
    #[test]
    fn the_pages_of_a_row_step_in_place() {
        let t = table();
        let mut w = TutorialWindow::default();
        w.ask(40, [INVALID, INVALID, 0], true, &[], 0, &t);
        assert_eq!((w.text, w.ok_text), (42622, gui_tutorial::CONTINUE));
        w.frame(true, &mut Vec::new(), false);
        assert!(w.input_in(0x27, &t, &Client { paused: false }).contains(&Act::Refresh));
        assert_eq!((w.text, w.ok_text), (42623, gui_tutorial::CONTINUE));
        w.input_in(mb::EV_OK_BUTTON, &t, &Client { paused: false });
        assert_eq!((w.text, w.ok_text), (42624, gui_tutorial::OK));
        assert!(w.up);
        assert!(w.input_in(0x27, &t, &Client { paused: false }).contains(&Act::Remove));
    }

    /// A row without an icon after one with an icon: does not touch the image, the answer cleared flag 0x10
    /// so neither the box nor the "taken" line shows the earlier row's icon.
    #[test]
    fn a_row_without_an_icon_shows_none_after_one_with_an_icon() {
        let t = table();
        let mut w = TutorialWindow::default();
        w.ask(43, [INVALID, INVALID, 0], true, &[], 0, &t);
        w.frame(true, &mut Vec::new(), false);
        w.input_in(0x27, &t, &Client { paused: false });
        assert!(!w.up);
        let (taken, acts) = w.ask(50, [INVALID, INVALID, 0], true, &[], 0, &t);
        assert!(taken);
        assert_eq!(w.icon.as_deref(), Some("i_attack"), "the image stays in the label");
        assert_eq!(w.shown_icon(), None);
        let line = acts.iter().find_map(|a| if let Act::Note(n) = a { Some(n.clone()) } else { None }).unwrap();
        assert!(line.contains("icon none"), "{line}");
    }

    /// The icon: a row's own (i_attack) is shown; a controller button's (uibut_Start) is not set.
    #[test]
    fn the_rows_icon() {
        let t = table();
        let mut w = TutorialWindow::default();
        w.ask(43, [INVALID, INVALID, 0], true, &[], 0, &t);
        assert_eq!(w.icon.as_deref(), Some("i_attack"));
        assert!(w.mbox.shown().icon);
        let mut w = TutorialWindow::default();
        w.ask(7, [INVALID, INVALID, 0], true, &[], 0, &t);
        assert_eq!(w.icon, None);
    }

    /// One slot: a second call before the frame overwrites the first (only the second is shown); a call while the box is
    /// up changes its page in place and is marked seen at the frame without a second AddPanel.
    #[test]
    fn a_second_call_overwrites_or_changes_the_box_up() {
        let t = table();
        let mut w = TutorialWindow::default();
        w.ask(50, [INVALID, INVALID, 0], true, &[], 0, &t);
        w.ask(43, [INVALID, INVALID, 0], true, &[], 0, &t);
        let mut bits = Vec::new();
        w.frame(true, &mut bits, false);
        assert!(seen(&bits, 43) && !seen(&bits, 50));
        assert_eq!(w.text, 48221);
        let (_, acts) = w.ask(50, [INVALID, INVALID, 0], true, &bits, 0, &t);
        assert!(acts.contains(&Act::Refresh));
        assert_eq!(w.text, 48228);
        let acts = w.frame(true, &mut bits, false);
        assert!(seen(&bits, 50));
        assert!(!acts.contains(&Act::Add));
        assert!(w.up);
    }
}
