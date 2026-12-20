//! The dispatch table slots (CSWGuiDialog's, inherited by the cinematic, computer and computer camera windows where those do not
//! override them): 0x70 virtual method (a reply picked by number), 0x7c virtual method, 0x80 virtual method (a line with no
//! replies), 0x84 virtual method.
//!
//! - **** (CGuiInGame::CloseDialog's call): bit 2 set, then (the Steam achievements 5 and 0x30
//! when their pending flags are set).

/// bits.
pub mod flag {
    /// Bit 0: virtual method has given the window a line.
    pub const LINE: u32 = 1;
    /// Bit 1: the kept line waits to be shown.
    pub const PENDING: u32 = 2;
    /// Bit 2: the window waits.
    pub const WAITING: u32 = 4;
}

/// The dispatch table slots of the four virtuals.
pub const SLOT_PICK: u32 = 0x70;
pub const SLOT_32: u32 = 0x7c;
pub const SLOT_LINE: u32 = 0x80;
pub const SLOT_SHOW: u32 = 0x84;
/// The fields' offsets in the window.
pub const REPLY_COUNT: u32 = 0x70;
pub const F275C: u32 = 0x275c;
pub const LIST: u32 = 0x2760;
pub const MESSAGE: u32 = 0x2a50;
pub const MESSAGE_TEXT_PARAMS: u32 = 0x2b40;
pub const MESSAGE_TEXT: u32 = 0x2b28;
pub const KEPT: u32 = 0x2bb0;
pub const FLAGS: u32 = 0x2bb8;
pub const TOP_PANEL: u32 = 0x2bbc;

/// Which window's overrides run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// CSWGuiDialog's own.
    Base,
    /// CSWGuiDialogCinematic.
    Cinematic,
}

/// What these functions reach outside the window's fields, one method per call or read, in the game's terms.
pub trait Host {
    /// CClientExoApp::GetInGameGui, then CGuiInGame::IsCameraDialog.
    fn is_camera_dialog(&mut self) -> bool;
    /// CClientExoApp::GetClientOptions' bit 2 (Subtitles).
    fn subtitles(&mut self) -> bool;
    /// The in-game GUI's (read), and its zeroing.
    fn reading(&mut self) -> u32;
    fn clear_reading(&mut self);
    /// CSWGuiTextParams::SetText on LBL_MESSAGE's text parameters.
    fn set_message_text(&mut self, text: &[u8]);
    fn achievement_pick(&mut self, n: i32);
    fn achievements_close(&mut self);
    /// The in-game GUI's, then CGuiInGame::UpdateDialog.
    fn queue_selection(&mut self, n: i32, count: i32, flag: u32);
    fn update_dialog(&mut self);
}

/// The cinematic window's calls past [`Host`]'s.
pub trait CinematicHost: Host {
    /// LBL_MESSAGE's extent.
    fn message_extent(&mut self) -> [i32; 4];
    /// The CSWGuiText : its dispatch table +8 (the ideal height).
    fn message_ideal_height(&mut self) -> i32;
    /// LBL_MESSAGE's SetExtent.
    fn set_message_extent(&mut self, e: [i32; 4]);
    fn window_extent(&mut self) -> [i32; 4];
    fn set_window_top_and_height(&mut self, top: i32, height: i32);
    fn gui_size(&mut self) -> (i16, i16);
    fn bottom_bar_layout(&mut self, left: i32, top: i32, width: i32, height: i32);
    fn set_top_text(&mut self, text: &[u8]);
    fn top_panel_present(&mut self) -> bool;
    fn remove_top_panel(&mut self);
}

/// CSWGuiDialog's fields these functions read and write.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Window {
    pub replies: i32,
    pub f275c: u32,
    pub list_visible: bool,
    pub message_visible: bool,
    pub kept: Vec<u8>,
    pub flags: u32,
}

impl Window {
    /// virtual method.
    pub fn dialog_set_mode(&mut self, value: u32) {
        self.f275c = value;
    }

    /// virtual method on a window of `kind`: a line with no replies.
    pub fn dialog_set_entry_text<H: CinematicHost>(&mut self, kind: Kind, host: &mut H, text: &[u8]) {
        self.list_visible = false;
        self.message_visible = false;
        self.kept = text.to_vec();
        if self.flags & flag::WAITING != 0 && host.is_camera_dialog() {
            self.flags &= !flag::WAITING;
            self.flags |= flag::PENDING;
        } else {
            self.dialog_refresh_view(kind, host);
        }
        self.flags |= flag::LINE;
    }

    pub fn dialog_refresh_view<H: CinematicHost>(&mut self, kind: Kind, host: &mut H) {
        self.base_vfunction34(host);
        if kind == Kind::Cinematic {
            cinematic_layout(host);
        }
    }

    /// CSWGuiDialog::virtual method.
    pub fn base_vfunction34<H: Host>(&mut self, host: &mut H) {
        self.flags &= !flag::PENDING;
        if host.subtitles() || host.reading() != 0 {
            host.set_message_text(&self.kept);
            host.clear_reading();
        }
        self.message_visible = true;
    }

    /// : the window waits.
    pub fn close_wait<H: Host>(&mut self, host: &mut H) {
        self.flags |= flag::WAITING;
        host.achievements_close();
    }

    pub fn dialog_set_reply_count<H: CinematicHost>(&mut self, kind: Kind, host: &mut H, n: i32) -> bool {
        let took = self.base_vfunction29(host, n);
        match kind {
            Kind::Base => took,
            Kind::Cinematic => {
                if took {
                    host.set_top_text(b"");
                    if host.top_panel_present() {
                        host.remove_top_panel();
                    }
                }
                true
            }
        }
    }

    /// CSWGuiDialog::virtual method.
    pub fn base_vfunction29<H: Host>(&mut self, host: &mut H, n: i32) -> bool {
        if n >= self.replies {
            return false;
        }
        host.achievement_pick(n);
        host.queue_selection(n, self.replies, 1);
        host.update_dialog();
        true
    }
}

/// CSWGuiDialogCinematic::virtual method's own part: LBL_MESSAGE grown to its text, the window with it, the
/// bottom bar from the window's top.
fn cinematic_layout<H: CinematicHost>(host: &mut H) {
    let mut e = host.message_extent();
    let ideal = host.message_ideal_height();
    let grow = ideal.wrapping_sub(e[3]);
    if grow > 0 {
        let w = host.window_extent();
        host.set_window_top_and_height(w[1].wrapping_sub(grow), w[3].wrapping_add(grow));
        e[3] = e[3].wrapping_add(grow);
    }
    host.set_message_extent(e);
    let w = host.window_extent();
    let (gw, gh) = host.gui_size();
    host.bottom_bar_layout(0, w[1], i32::from(gw), i32::from(gh).wrapping_sub(w[1]));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host that records every call in order, with the reads it is given.
    #[derive(Default)]
    struct Rec {
        camera: bool,
        subtitles: bool,
        reading: u32,
        message: [i32; 4],
        ideal: i32,
        window: [i32; 4],
        gui: (i16, i16),
        top_present: bool,
        calls: Vec<String>,
    }

    impl Host for Rec {
        fn is_camera_dialog(&mut self) -> bool {
            self.calls.push("IsCameraDialog".into());
            self.camera
        }
        fn subtitles(&mut self) -> bool {
            self.calls.push("GetClientOptions".into());
            self.subtitles
        }
        fn reading(&mut self) -> u32 {
            self.calls.push("reading".into());
            self.reading
        }
        fn clear_reading(&mut self) {
            self.calls.push("reading = 0".into());
            self.reading = 0;
        }
        fn set_message_text(&mut self, text: &[u8]) {
            self.calls.push(format!("SetText {}", String::from_utf8_lossy(text)));
        }
        fn achievement_pick(&mut self, n: i32) {
            self.calls.push(format!("{n}"));
        }
        fn achievements_close(&mut self) {
            self.calls.push("internal".into());
        }
        fn queue_selection(&mut self, n: i32, count: i32, flag: u32) {
            self.calls.push(format!("{n} {count} {flag}"));
        }
        fn update_dialog(&mut self) {
            self.calls.push("UpdateDialog".into());
        }
    }

    impl CinematicHost for Rec {
        fn message_extent(&mut self) -> [i32; 4] {
            self.message
        }
        fn message_ideal_height(&mut self) -> i32 {
            self.calls.push("ideal".into());
            self.ideal
        }
        fn set_message_extent(&mut self, e: [i32; 4]) {
            self.calls.push(format!("label {e:?}"));
            self.message = e;
        }
        fn window_extent(&mut self) -> [i32; 4] {
            self.window
        }
        fn set_window_top_and_height(&mut self, top: i32, height: i32) {
            self.calls.push(format!("window {top} {height}"));
            self.window[1] = top;
            self.window[3] = height;
        }
        fn gui_size(&mut self) -> (i16, i16) {
            self.gui
        }
        fn bottom_bar_layout(&mut self, left: i32, top: i32, width: i32, height: i32) {
            self.calls.push(format!("{left} {top} {width} {height}"));
        }
        fn set_top_text(&mut self, text: &[u8]) {
            self.calls.push(format!("{:?}", String::from_utf8_lossy(text)));
        }
        fn top_panel_present(&mut self) -> bool {
            self.calls.push("IsCached".into());
            self.top_present
        }
        fn remove_top_panel(&mut self) {
            self.calls.push("RemovePanel".into());
        }
    }

    #[test]
    fn the_offsets_are_expected() {
        assert_eq!((F275C, LIST, MESSAGE, KEPT, FLAGS), (0x275c, 0x2760, 0x2a50, 0x2bb0, 0x2bb8));
        assert_eq!((MESSAGE_TEXT_PARAMS, MESSAGE_TEXT, TOP_PANEL, REPLY_COUNT), (0x2b40, 0x2b28, 0x2bbc, 0x70));
        // LBL_MESSAGE's text parameters are its text's.
        assert_eq!(MESSAGE_TEXT_PARAMS - MESSAGE, 0xf0);
        assert_eq!(MESSAGE_TEXT - MESSAGE, 0xd8);
        assert_eq!((SLOT_PICK, SLOT_32, SLOT_LINE, SLOT_SHOW), (0x70, 0x7c, 0x80, 0x84));
    }

    #[test]
    fn dialog_set_mode_keeps_its_argument() {
        let mut w = Window::default();
        w.dialog_set_mode(0x1234_5678);
        assert_eq!(w.f275c, 0x1234_5678);
    }

    /// virtual method then CSWGuiDialog::virtual method: the two controls hidden, the text kept, shown at once (subtitles on)
    /// bit 0 set and bit 1 clear.
    #[test]
    fn a_line_goes_on_the_message_label_with_subtitles_on() {
        let mut w = Window { list_visible: true, message_visible: true, flags: flag::PENDING, ..Window::default() };
        let mut h = Rec { subtitles: true, ..Rec::default() };
        w.dialog_set_entry_text(Kind::Base, &mut h, b"Hello");
        assert_eq!(h.calls, ["GetClientOptions", "SetText Hello", "reading = 0"]);
        assert_eq!(w.kept, b"Hello");
        assert!(!w.list_visible && w.message_visible);
        assert_eq!(w.flags, flag::LINE);
    }

    /// Subtitles off: the text goes on the label only when the in-game GUI's is set (and that is zeroed); the
    /// label is shown either way. Without the window waiting, IsCameraDialog is not asked.
    #[test]
    fn subtitles_off_shows_the_text_only_with_the_reading_value() {
        let mut w = Window::default();
        let mut h = Rec { reading: 1, ..Rec::default() };
        w.dialog_set_entry_text(Kind::Base, &mut h, b"A");
        assert_eq!(h.calls, ["GetClientOptions", "reading", "SetText A", "reading = 0"]);
        assert_eq!(h.reading, 0);
        let mut h = Rec::default();
        w.dialog_set_entry_text(Kind::Base, &mut h, b"B");
        assert_eq!(h.calls, ["GetClientOptions", "reading"]);
        assert!(w.message_visible);
        assert_eq!(w.kept, b"B");
    }

    /// The window waiting in a camera dialog: the line is kept, not shown; bit 2 becomes bit 1, bit 0
    /// set. Waiting outside a camera dialog: shown, and bit 2 stays.
    #[test]
    fn a_waiting_window_in_a_camera_dialog_holds_the_line() {
        let mut w = Window { message_visible: true, ..Window::default() };
        let mut h = Rec { camera: true, subtitles: true, ..Rec::default() };
        w.close_wait(&mut h);
        assert_eq!(w.flags, flag::WAITING);
        assert_eq!(h.calls, ["internal"]);
        h.calls.clear();
        w.dialog_set_entry_text(Kind::Base, &mut h, b"held");
        assert_eq!(h.calls, ["IsCameraDialog"]);
        assert_eq!(w.flags, flag::LINE | flag::PENDING);
        assert!(!w.message_visible);
        // virtual method later: the line shown, bit 1 cleared.
        h.calls.clear();
        w.dialog_refresh_view(Kind::Base, &mut h);
        assert_eq!(h.calls, ["GetClientOptions", "SetText held", "reading = 0"]);
        assert_eq!(w.flags, flag::LINE);
        let mut w = Window { flags: flag::WAITING, ..Window::default() };
        let mut h = Rec { subtitles: true, ..Rec::default() };
        w.dialog_set_entry_text(Kind::Base, &mut h, b"x");
        assert_eq!(h.calls, ["IsCameraDialog", "GetClientOptions", "SetText x", "reading = 0"]);
        assert_eq!(w.flags, flag::WAITING | flag::LINE);
    }

    /// virtual method: below the count the achievement call, and UpdateDialog, answering true
    /// at or past it nothing and false; a negative number passes the signed compare.
    #[test]
    fn a_number_picks_only_below_the_reply_count() {
        let mut w = Window { replies: 3, ..Window::default() };
        let mut h = Rec::default();
        assert!(w.dialog_set_reply_count(Kind::Base, &mut h, 2));
        assert_eq!(h.calls, ["2", "2 3 1", "UpdateDialog"]);
        h.calls.clear();
        assert!(!w.dialog_set_reply_count(Kind::Base, &mut h, 3));
        assert!(h.calls.is_empty());
        assert!(w.dialog_set_reply_count(Kind::Base, &mut h, -1));
    }

    /// The cinematic's virtual method: after a pick the top text emptied and the top panel removed when the manager has it
    /// it answers 1 even when the pick was out of range (and then does nothing more).
    #[test]
    fn the_cinematic_pick_empties_the_top_and_answers_one() {
        let mut w = Window { replies: 1, ..Window::default() };
        let mut h = Rec { top_present: true, ..Rec::default() };
        assert!(w.dialog_set_reply_count(Kind::Cinematic, &mut h, 0));
        assert_eq!(h.calls, ["0", "0 1 1", "UpdateDialog", "\"\"", "IsCached", "RemovePanel"]);
        let mut h = Rec::default();
        assert!(w.dialog_set_reply_count(Kind::Cinematic, &mut h, 0));
        assert_eq!(h.calls.last().map(String::as_str), Some("IsCached"));
        let mut h = Rec::default();
        assert!(w.dialog_set_reply_count(Kind::Cinematic, &mut h, 5));
        assert!(h.calls.is_empty());
    }

    /// The cinematic's virtual method: the label 40 high whose text wants 70: the window up by 30 and 30 taller, the
    /// label 70 high; the bottom bar from the window's new top over the GUI's width, to the GUI's bottom. A text no
    /// taller than the label leaves both and still lays the bar out.
    #[test]
    fn the_cinematic_grows_the_window_to_the_text_and_lays_out_the_bottom_bar() {
        let mut w = Window::default();
        let mut h = Rec { subtitles: true, message: [5, 10, 600, 40], ideal: 70, window: [20, 600, 1240, 100], gui: (1280, 720), ..Rec::default() };
        w.dialog_refresh_view(Kind::Cinematic, &mut h);
        assert_eq!(h.calls, ["GetClientOptions", "SetText ", "reading = 0", "ideal", "window 570 130", "label [5, 10, 600, 70]", "0 570 1280 150"]);
        let mut h = Rec { subtitles: true, message: [5, 10, 600, 40], ideal: 40, window: [20, 600, 1240, 100], gui: (1280, 720), ..Rec::default() };
        w.dialog_refresh_view(Kind::Cinematic, &mut h);
        assert_eq!(&h.calls[3..], ["ideal", "label [5, 10, 600, 40]", "0 600 1280 120"]);
    }
}
