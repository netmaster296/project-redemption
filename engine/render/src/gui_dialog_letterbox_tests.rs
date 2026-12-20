use super::*;
use tsl_render::dialog_window::flag;

fn world() -> Option<MemWorld<ResHost>> {
    let game = tsl_render::steam_install()?;
    Some(crate::gui::Gui::world(&game, None, 1280, 720).expect("the GUI's world"))
}

/// The window as `--play` makes it (built, then taken out until a conversation), a cinematic conversation up.
fn cinematic(w: &mut MemWorld<ResHost>) -> Dialog {
    let mut d = Dialog::new(w).expect("dialog");
    d.detach(w).expect("detach");
    d.camera_dialog = true;
    d.attach(w).expect("attach");
    d
}

/// first show of the cinematic window: the three set-ups, each bar added, then the window.
fn first_show(d: &mut Dialog, w: &mut MemWorld<ResHost>) {
    for (which, offset) in [(0x008b_af10, 0x68), (0x008b_aca0, 0x60), (0x008b_ada0, 0x64)] {
        d.bar_setup(w, which).expect("set-up");
        d.add_panel(w, offset, 0).expect("add bar");
    }
    d.add_panel(w, 0x40, 0).expect("add window");
}

fn panel_texts(w: &mut MemWorld<ResHost>, panel: u32) -> Vec<String> {
    w.take_draws();
    w.tcall(crate::gui::F_PANEL_DRAW, panel, &[0f32.to_bits()]).expect("draw");
    texts(&w.take_draws())
}

fn visible(w: &mut MemWorld<ResHost>, c: u32) -> bool {
    w.r32(c + control::FLAGS).expect("flags") & control::VISIBLE != 0
}

/// CSWGuiDialog's constructor leaves at 5 (a line given, the window waiting) and invalid.
#[test]
fn a_new_window_waits() {
    let Some(mut w) = world() else { return };
    let d = Dialog::new(&mut w).expect("dialog");
    assert_eq!(d.window.flags, flag::LINE | flag::WAITING);
    assert_eq!(d.window.f275c, 0x7f00_0000);
}

/// The first line of a camera dialog is kept, not shown, and a skip
/// is refused; the bars slide (the top grows by ftol(86 / 0.5 x dt), the bottom's top rises by
/// ftol(-100 / 0.5 x dt)); when the bottom bar passes its target runs virtual method and the line shows.
#[test]
fn a_camera_dialogs_first_line_waits_for_the_bottom_bar() {
    let Some(mut w) = world() else { return };
    let mut d = cinematic(&mut w);
    assert!(d.panels().is_empty(), "nothing is in the manager before");
    assert!(!d.window_in_manager());
    first_show(&mut d, &mut w);
    assert_eq!(d.panels(), vec![d.bar_top, d.bar_bottom, d.panel]);
    assert_eq!((d.bars.top.extent, d.bars.top.target), ([0, 0, 1280, 0], [0, 0, 1280, 86]));
    assert_eq!((d.bars.bottom.extent, d.bars.bottom.target), ([0, 720, 1280, 86], [0, 620, 1280, 86]));
    d.show_message(&mut w, b"Hello there.").expect("line");
    assert_eq!(d.window.flags, flag::LINE | flag::PENDING, "the line waits for the letterbox");
    assert!(!visible(&mut w, d.message));
    assert_eq!(d.input(&mut w, EV_ACCEPT).expect("input"), None, "no skip while the line waits");
    let f = d.bars_frame(&mut w, 0.25).expect("frame");
    assert_eq!(f, BarsFrame::default());
    assert_eq!((d.bars.top.extent[3], d.bars.bottom.extent[1]), (43, 670));
    assert_eq!(extent(&mut w, d.bar_top).expect("top"), [0, 0, 1280, 43]);
    assert_eq!(extent(&mut w, d.bar_bottom).expect("bottom"), [0, 670, 1280, 50]);
    d.bars_frame(&mut w, 0.25).expect("frame");
    let f = d.bars_frame(&mut w, 0.25).expect("frame");
    assert!(f.bottom_arrived && f.top_settled);
    d.show_kept(&mut w).expect("virtual method");
    assert_eq!(d.window.flags, flag::LINE);
    assert!(visible(&mut w, d.message));
    let panel = d.panel;
    assert!(panel_texts(&mut w, panel).iter().any(|t| t.contains("Hello there.")));
    assert_eq!(d.input(&mut w, EV_ACCEPT).expect("input"), Some(0), "the skip once the line is up");
    // Settled: the frames move nothing.
    assert_eq!(d.bars_frame(&mut w, 0.25).expect("frame"), BarsFrame::default());
}

/// The next line of the same conversation shows at once (bit 2 went with the first).
#[test]
fn only_the_first_line_waits() {
    let Some(mut w) = world() else { return };
    let mut d = cinematic(&mut w);
    first_show(&mut d, &mut w);
    d.show_message(&mut w, b"One.").expect("line");
    for _ in 0..3 {
        d.bars_frame(&mut w, 0.25).expect("frame");
    }
    d.show_kept(&mut w).expect("virtual method");
    d.show_message(&mut w, b"Two.").expect("line");
    assert_eq!(d.window.flags, flag::LINE);
    assert!(visible(&mut w, d.message));
}

/// does nothing (no text, no bar) while the top bar has not settled; afterwards the top text is set and the
/// top bar's layout takes the panel's bottom.
#[test]
fn the_top_text_waits_for_the_top_bar() {
    let Some(mut w) = world() else { return };
    let mut d = cinematic(&mut w);
    first_show(&mut d, &mut w);
    d.set_top_text(&mut w, b"Early.").expect("top");
    let top = d.top;
    assert!(!panel_texts(&mut w, top).iter().any(|t| t.contains("Early.")));
    for _ in 0..3 {
        d.bars_frame(&mut w, 0.25).expect("frame");
    }
    assert!(d.bars.top.settled);
    d.set_top_text(&mut w, b"Late.").expect("top");
    assert!(panel_texts(&mut w, top).iter().any(|t| t.contains("Late.")));
    assert_eq!(d.bars.top.extent, d.bars.top.target);
    assert_eq!(extent(&mut w, d.bar_top).expect("top"), d.bars.top.extent);
}

/// CloseDialog: the bars and the window out of the manager at once, the bars no longer settled, the window waiting
/// : the next conversation's first line waits for the bars again.
#[test]
fn a_closed_conversation_takes_the_bars_away_and_the_next_one_slides_them_in_again() {
    let Some(mut w) = world() else { return };
    let mut d = cinematic(&mut w);
    first_show(&mut d, &mut w);
    d.show_message(&mut w, b"One.").expect("line");
    for _ in 0..3 {
        d.bars_frame(&mut w, 0.25).expect("frame");
    }
    d.show_kept(&mut w).expect("virtual method");
    d.close_wait(&mut w);
    d.detach(&mut w).expect("detach");
    assert!(d.panels().is_empty());
    assert!(!d.bars.top.settled && !d.bars.bottom.settled);
    assert_eq!(d.bars.added, [false; 3]);
    d.attach(&mut w).expect("attach");
    first_show(&mut d, &mut w);
    assert_eq!(d.bars.top.extent[3], 0, "the top bar starts closed again");
    d.show_message(&mut w, b"Again.").expect("line");
    assert_eq!(d.window.flags, flag::LINE | flag::PENDING);
}

/// Without the in-game GUI (the standalone window) there is no camera dialog: the line shows at once and the bars stand
/// at their extents.
#[test]
fn the_standalone_window_shows_its_line_at_once() {
    let Some(mut w) = world() else { return };
    let mut d = Dialog::new(&mut w).expect("dialog");
    d.show_message(&mut w, b"Now.").expect("line");
    assert_eq!(d.window.flags, flag::LINE | flag::WAITING);
    assert!(visible(&mut w, d.message));
    assert_eq!(d.bars_frame(&mut w, 0.25).expect("frame"), BarsFrame::default());
}
