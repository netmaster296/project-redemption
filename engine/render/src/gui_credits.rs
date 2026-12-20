//! credits.2da's rows (15 in the install) give each page's strref in column Name (a cell that
//! isn't a number is 0). The pages show one after another as the list box's only item, a label
//! made like the list's PROTOITEM in the box inset by 0x2c pixels (0x28 for the box inside the
//! panel, 4 more inside it), set to the strref (SetStrRef) centred (alignment 0x12, the colour
//! of the.gui). Each page's alpha runs 1 second up, holds to
//! 3 s, runs 1 second down (alpha = 1 - t), waits hidden to 2 s, then the next page follows:
//! the clock loses 2 or 3 seconds at each turn, never reset. shows page n
//! and, when it is the last (count - 1 <= n), changes to the scrolling mode: alignment 10, alpha
//! 1.0, the text fetched from the talk table and padded before and after with
//! ftol(label height / (line height * panel height / 480)) + 1 newlines (so it scrolls in
//! from below and out above), the label made as tall as the text, and the scroll interval
//! 360.0 / the label's height (a float) seconds. The frame (virtual method; nothing while the
//! server is paused) scrolls the list box by its event 0x32 each interval until the scroll
//! bar's current value reaches its maximum, then waits for the credits music to end and
//! closes. Accept and back events (0x27, 0x28, 0x2d, 0x2e) on a press close it at once (the
//! panel's remove flag). OnPanelAdded hides the mouse (0x80), makes the in-game gui
//! unpausable, takes the input class 2 and starts the music on a streaming source of priority
//! group 4, restype 8; the destructor undoes them and fades the dialog's ambient track.

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{label, listbox, manager, scrollbar, text};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};

use crate::gui::{Controls, ResHost};
use crate::gui_menu::{self, Panel};

pub const GUI: &str = "credits_p";
/// CSWGuiPanel::SetExtent.
pub const F_PANEL_SET_EXTENT: u32 = 0x0040_e980;
/// The list box's tag, the only control the constructor loads.
pub const LIST: &str = "LB_CREDITS";
/// The box inside the panel: its inset (0x28) and the label's inside that (4).
pub const BOX_INSET: i32 = 0x28;
pub const LABEL_INSET: i32 = 4;
/// The alignment of a page (0x12) and of the scrolling text (10).
pub const ALIGN_PAGE: u32 = 0x12;
pub const ALIGN_LAST: u32 = 10;
/// The scroll interval's numerator, the base height the panel's height is over (480.0).
pub const SCROLL_SECONDS: f32 = 360.0;
/// The list's scroll event (down) and the events that close it.
pub const EV_SCROLL_DOWN: u32 = 0x32;
pub const CLOSING_EVENTS: [u32; 4] = [0x27, 0x28, 0x2d, 0x2e];
/// The music's priority group and restype.
pub const MUSIC_GROUP: u8 = 4;
pub const MUSIC_TYPE: u16 = 8;

/// What a step asks the view for.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// The label's text alignment.
    Alignment(u32),
    /// The label's text alpha.
    Alpha(f32),
    /// : the page's text; `last` the scrolling one (fetched, padded, the label sized).
    Page { strref: u32, last: bool },
    /// The interval of the scrolling text: 360 over the label's height as it is now (after the page).
    Interval,
    /// The panel asked to close.
    Close,
}

/// The screen's state (the fields of CSWGuiInGameCredits the handlers use).
#[derive(Clone, Debug, PartialEq)]
pub struct Credits {
    /// : each row's strref (0 where Name wasn't a number); its count (a byte).
    pub pages: Vec<u32>,
    pub count: u8,
    /// : the page to show next (a byte).
    pub page: u8,
    /// : pages (1) or the scrolling text (0).
    pub paging: bool,
    /// : the page's alpha is rising (1) or falling (0).
    pub rising: bool,
    pub scroll_clock: f32,
    pub clock: f32,
    /// : seconds between scroll steps.
    pub interval: f32,
    /// : the text's alpha.
    pub alpha: f32,
    /// file: the music (the constructor's second argument).
    pub music: String,
    /// : the input class OnPanelAdded found (GetInputClass), for the destructor to put back.
    pub saved_input_class: i32,
}

/// What OnPanelAdded calls, in its order.
#[derive(Clone, Debug, PartialEq)]
pub enum Added {
    /// CClientExoApp::HideMouse(0x80).
    HideMouse(u32),
    /// CClientExoApp::GetInGameGui, then CGuiInGame::SetGlobalUnpauseableState(1).
    Unpauseable(u32),
    /// CSWGuiPanel::virtual method (the panel's own OnPanelAdded), after the input class is kept.
    Panel,
    /// CClientExoApp::SetInputClass(2, 1).
    SetInputClass(i32, u32),
    /// allocator(4) and CExoStreamingSoundSource(0); when it was made, SetPriorityGroup(4) and
    /// Play(the music's resref, restype 8, 0, 1, 0).
    Music { name: String, group: u8, restype: u16 },
}

impl Credits {
    /// The constructor's rows and. The effects are the calls of
    /// and the alignment and alpha sets after it.
    pub fn new(names: &[Option<i32>], music: &str) -> (Credits, Vec<Effect>) {
        let pages: Vec<u32> = names.iter().map(|n| n.unwrap_or(0) as u32).collect();
        let mut c = Credits {
            count: pages.len() as u8,
            pages,
            page: 0,
            paging: true,
            rising: true,
            scroll_clock: 0.0,
            clock: 0.0,
            interval: 0.0,
            alpha: 0.0,
            music: music.to_string(),
            saved_input_class: 0,
        };
        let mut fx = c.next_page();
        fx.push(Effect::Alignment(ALIGN_PAGE));
        c.alpha = 0.0;
        fx.push(Effect::Alpha(0.0));
        (c, fx)
    }

    /// CSWGuiInGameCredits::virtual method, OnPanelAdded: the mouse hidden (0x80), the in-game GUI unpausable, the
    /// input class (`input_class`, GetInputClass's) kept, the panel's own OnPanelAdded, the input class 2
    /// then the music on a new streaming source of priority group 4 as restype 8.
    pub fn on_panel_added(&mut self, input_class: i32, source_made: bool) -> Vec<Added> {
        let mut out = vec![Added::HideMouse(0x80), Added::Unpauseable(1)];
        self.saved_input_class = input_class;
        out.push(Added::Panel);
        out.push(Added::SetInputClass(2, 1));
        if source_made {
            out.push(Added::Music { name: self.music.clone(), group: MUSIC_GROUP, restype: MUSIC_TYPE });
        }
        out
    }

    /// : the page at `page` shown (the last one switches to the scrolling mode) and
    /// the page counter advanced.
    pub fn next_page(&mut self) -> Vec<Effect> {
        let mut fx = Vec::new();
        let last = i32::from(self.count) - 1 <= i32::from(self.page);
        if last {
            self.paging = false;
            fx.push(Effect::Alignment(ALIGN_LAST));
            self.alpha = 1.0;
            fx.push(Effect::Alpha(1.0));
        }
        let strref = self.pages.get(usize::from(self.page)).copied().unwrap_or(0);
        fx.push(Effect::Page { strref, last });
        if !self.paging {
            fx.push(Effect::Interval);
        }
        self.page = self.page.wrapping_add(1);
        fx
    }

    /// virtual method: `paused` the server's pause state 2 (the update is skipped), `at_end` the
    /// scroll bar's cur == max, `music_playing` the music stream.
    /// `step` is one scroll of the list (its event 0x32); it answers the scroll bar's cur == max
    /// afterwards.
    pub fn frame(&mut self, dt: f32, paused: bool, at_end: bool, music_playing: bool, step: &mut dyn FnMut() -> bool) -> Vec<Effect> {
        if paused {
            return Vec::new();
        }
        if !self.paging { self.scroll(dt, at_end, music_playing, step) } else { self.fade(dt) }
    }

    /// : at the end the credits wait for the music to stop; else the clock adds the
    /// frame and each interval it holds is one scroll step, up to the end.
    fn scroll(&mut self, dt: f32, at_end: bool, music_playing: bool, step: &mut dyn FnMut() -> bool) -> Vec<Effect> {
        if at_end {
            return if music_playing { Vec::new() } else { vec![Effect::Close] };
        }
        self.scroll_clock += dt;
        loop {
            // `interval < clock == (interval == clock)` returns while the clock is under the
            // interval (an unordered compare returns too).
            if !matches!(self.interval.partial_cmp(&self.scroll_clock), Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)) {
                return Vec::new();
            }
            let end = step();
            self.scroll_clock -= self.interval;
            if end {
                return Vec::new();
            }
        }
    }

    /// : the fading pages.
    fn fade(&mut self, dt: f32) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.clock += dt;
        if self.clock < 1.0 {
            self.alpha = if !self.rising { 1.0 - self.clock / 1.0 } else { self.clock / 1.0 };
            fx.push(Effect::Alpha(self.alpha));
        } else if !self.rising {
            if self.clock < 2.0 {
                self.alpha = 0.0;
                fx.push(Effect::Alpha(0.0));
            } else {
                self.alpha = 0.0;
                fx.push(Effect::Alpha(0.0));
                // `clock -= ftol(clock / 2.0) * 2.0`, in x87 doubles, stored as f32.
                self.clock = (f64::from(self.clock) - f64::from((f64::from(self.clock) / 2.0) as i32) * 2.0) as f32;
                self.rising = true;
                fx.extend(self.next_page());
            }
        } else if self.clock < 3.0 {
            self.alpha = 1.0;
            fx.push(Effect::Alpha(1.0));
        } else {
            self.alpha = 1.0;
            fx.push(Effect::Alpha(1.0));
            // `clock -= ftol(clock / 3.0) * 3.0`.
            self.clock = (f64::from(self.clock) - f64::from((f64::from(self.clock) / 3.0) as i32) * 3.0) as f32;
            self.rising = false;
        }
        fx
    }

    /// virtual method for an event and its flag.
    pub fn input(&self, event: u32, pressed: bool) -> Vec<Effect> {
        if pressed && CLOSING_EVENTS.contains(&event) { vec![Effect::Close] } else { Vec::new() }
    }
}

/// credits.2da's Name column as the constructor reads it: each row's int, None where it isn't one.
pub fn table(host: &mut ResHost) -> Vec<Option<i32>> {
    let Some(t) = host.res.read("credits", "2da").ok().flatten().and_then(|d| tsl_formats::twoda::TwoDA::parse(&d).ok()) else { return Vec::new() };
    (0..t.rows()).map(|r| t.get(r, "name").and_then(|v| v.trim().parse::<i32>().ok())).collect()
}

/// The text of the scrolling page: `n` newlines, the text, `n` newlines.
pub fn padded(text: &[u8], n: i32) -> Vec<u8> {
    let pad = vec![b'\n'; n.max(0) as usize];
    [pad.clone(), text.to_vec(), pad].concat()
}

/// The newlines before and after the scrolling text: ftol(label height / (line height * panel
/// height / 480)) + 1.
pub fn pad_lines(label_height: i32, line_height: i32, panel_height: i32) -> i32 {
    let per = f64::from(line_height) * f64::from(panel_height) / 480.0;
    gui_menu::ftol(f64::from(label_height) / per) + 1
}

/// The built screen.
pub struct Screen {
    pub p: Panel,
    pub credits: Credits,
    pub list: u32,
    pub label: u32,
    pub log: Vec<String>,
    pub closed: bool,
    /// The server is paused (the update is skipped).
    pub paused: bool,
    /// Seconds since the last scroll report.
    seconds: f32,
}

impl Screen {
    pub fn build(w: &mut MemWorld<ResHost>, music: &str) -> Res<Screen> {
        let p = gui_menu::build(w, GUI, &[(LIST, 1)])?;
        let list = p.get(LIST).unwrap_or(0);
        let m = w.manager;
        let (mw, mh) = (i32::from(w.r16(m + manager::WIDTH)? as i16), i32::from(w.r16(m + manager::HEIGHT)? as i16));
        // The panel fills the screen; the box is inset by 0x28, the label by 4 more.
        let ext = gui_menu::put_extent(w, [0, 0, mw, mh])?;
        w.tcall(F_PANEL_SET_EXTENT, p.panel, &[ext])?;
        let ext = gui_menu::put_extent(w, [BOX_INSET, BOX_INSET, mw - 2 * BOX_INSET, mh - 2 * BOX_INSET])?;
        w.vcall(list, 0x04, &[ext])?;
        let proto = w.r32(list + listbox::PROTO)?;
        let lab = w.new_control(Class::Label)?;
        let rect = gui_menu::put_extent(w, [BOX_INSET + LABEL_INSET, BOX_INSET + LABEL_INSET, mw - 2 * BOX_INSET - 2 * LABEL_INSET, mh - 2 * BOX_INSET - 2 * LABEL_INSET])?;
        let scale = (f64::from(mh) / 480.0) as f32;
        if proto != 0 {
            w.vcall(lab, 0x98, &[rect, proto, scale.to_bits()])?;
        }
        w.reset_scratch();
        let names = table(&mut w.host);
        let (credits, fx) = Credits::new(&names, music);
        let mut s = Screen { p, credits, list, label: lab, log: Vec::new(), closed: false, paused: false, seconds: 0.0 };
        // AddPanel, then OnPanelAdded: the music.
        w.tcall(gui_menu::F_ADD_PANEL, m, &[s.p.panel, 3, 1])?;
        w.reset_scratch();
        s.apply(w, fx)?;
        s.log.push(format!("credits: {} pages, music {music} (group {MUSIC_GROUP}, type {MUSIC_TYPE})", s.credits.count));
        // OnPanelAdded's calls: the viewer keeps no client input class, pause state or hidden-mouse bits of its own (the
        // scene's class 0 is the one kept), so it logs those and plays the music.
        for a in s.credits.on_panel_added(0, true) {
            match a {
                Added::Music { name, .. } => {
                    crate::ui_audio::with(|au| au.music_play(&name));
                }
                Added::Panel => {}
                other => s.log.push(format!("credits: OnPanelAdded {other:?}")),
            }
        }
        Ok(s)
    }

    pub fn controls(&self) -> Controls {
        self.p.controls.clone()
    }

    pub fn panels(&self) -> Vec<u32> {
        vec![self.p.panel]
    }

    fn label_height(&self, w: &mut MemWorld<ResHost>) -> i32 {
        w.ri32(self.label + 4 + 12).unwrap_or(0)
    }

    fn at_end(&self, w: &mut MemWorld<ResHost>) -> bool {
        let bar = self.list + listbox::SCROLLBAR;
        match (w.ri32(bar + scrollbar::CUR), w.ri32(bar + scrollbar::MAX)) {
            (Ok(c), Ok(m)) => c == m,
            _ => true,
        }
    }

    fn apply(&mut self, w: &mut MemWorld<ResHost>, effects: Vec<Effect>) -> Res<()> {
        for e in effects {
            match e {
                Effect::Alignment(a) => {
                    w.tcall(gui_menu::F_SET_ALIGNMENT, self.label + label::TEXT + 0x18, &[a])?;
                    w.reset_scratch();
                }
                Effect::Alpha(a) => w.wf32(self.label + label::TEXT + text::ALPHA, a)?,
                Effect::Page { strref, last } => self.page(w, strref, last)?,
                Effect::Interval => {
                    let h = self.label_height(w);
                    self.credits.interval = SCROLL_SECONDS / h as f32;
                }
                Effect::Close => {
                    self.log.push("credits: closed".into());
                    crate::ui_audio::with(|a| a.music_stop());
                    self.closed = true;
                }
            }
        }
        Ok(())
    }

    fn page(&mut self, w: &mut MemWorld<ResHost>, strref: u32, last: bool) -> Res<()> {
        let params = self.label + label::TEXT + 0x18;
        if self.credits.paging {
            w.tcall(gui_menu::F_SET_STRREF, params, &[strref])?;
            w.reset_scratch();
        } else {
            let fetched = w.host.talk(strref);
            let h = self.label_height(w);
            let line = w.tcall(gui_menu::F_LINE_HEIGHT, self.label + label::TEXT, &[])? as i32;
            let panel_h = w.ri32(self.p.panel + tsl_gui::obj::panel::EXTENT + 12)?;
            let n = pad_lines(h, line.max(1), panel_h);
            gui_menu::set_text_at(w, params, &padded(&fetched, n))?;
        }
        w.tcall(gui_menu::F_LB_CLEAR, self.list, &[])?;
        if last {
            let mut e = [0i32; 4];
            for (i, v) in e.iter_mut().enumerate() {
                *v = w.ri32(self.label + 4 + 4 * i as u32)?;
            }
            e[3] = w.vcall(self.label + label::TEXT, 0x08, &[])? as i32;
            let at = gui_menu::put_extent(w, e)?;
            w.vcall(self.label, 0x04, &[at])?;
        }
        let arr = w.scratch(4)?;
        w.w32(arr, self.label)?;
        w.tcall(gui_menu::F_LB_SET_ITEMS_ARRAY, self.list, &[arr, 1, 0, 0, 0])?;
        w.tcall(gui_menu::F_LB_SELECT_CONTROL, self.list, &[self.label, 0])?;
        // The list's LINES take the box's height as a float.
        let le = w.ri32(self.list + 4 + 12)?;
        w.wf32(self.list + listbox::LINES, le as f32)?;
        w.reset_scratch();
        self.log.push(format!("credits: page {} strref {strref}{}", self.credits.page, if last { " (scrolling)" } else { "" }));
        Ok(())
    }

    /// Once a frame of `dt` seconds.
    pub fn frame(&mut self, w: &mut MemWorld<ResHost>, dt: f32) -> Res<()> {
        let at_end = self.at_end(w);
        let playing = crate::ui_audio::with(|a| a.music_playing()).unwrap_or(false);
        let h = self.label_height(w);
        let list = self.list;
        let mut err = None;
        let fx = {
            let mut step = || {
                if let Err(e) = w.vcall(list, 0x3c, &[EV_SCROLL_DOWN, 1]) {
                    err = Some(e);
                    return true;
                }
                w.reset_scratch();
                let bar = list + listbox::SCROLLBAR;
                match (w.ri32(bar + scrollbar::CUR), w.ri32(bar + scrollbar::MAX)) {
                    (Ok(c), Ok(m)) => c == m,
                    _ => true,
                }
            };
            self.credits.frame(dt, self.paused, at_end, playing, &mut step)
        };
        if let Some(e) = err {
            return Err(e);
        }
        if !self.credits.paging {
            self.seconds += dt;
            if self.seconds >= 30.0 {
                self.seconds -= 30.0;
                let bar = self.list + listbox::SCROLLBAR;
                let (c, m) = (w.ri32(bar + scrollbar::CUR)?, w.ri32(bar + scrollbar::MAX)?);
                self.log.push(format!("credits: scrolled {c} of {m} (a step every {} s, the label {h} tall)", self.credits.interval));
            }
        }
        self.apply(w, fx)
    }

    /// An input event of the panel.
    pub fn event(&mut self, w: &mut MemWorld<ResHost>, event: u32) -> Res<()> {
        let fx = self.credits.input(event, true);
        self.apply(w, fx)
    }

    /// A click: the full-screen label's 0x27 event closes it.
    pub fn clicked(&mut self, w: &mut MemWorld<ResHost>, _c: u32) -> Res<()> {
        self.event(w, 0x27)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: usize) -> Vec<Option<i32>> {
        (0..n).map(|i| Some(100 + i as i32)).collect()
    }

    /// OnPanelAdded: HideMouse(0x80), SetGlobalUnpauseableState(1), the input class kept before the
    /// panel's virtual method, SetInputClass(2, 1), then the music (group 4, type 8) only when allocator gave a source.
    #[test]
    fn on_panel_added_hides_the_mouse_keeps_the_class_and_plays_the_music() {
        let (mut c, _) = Credits::new(&[Some(1)], "mus_credits");
        let fx = c.on_panel_added(3, true);
        assert_eq!(
            fx,
            [
                Added::HideMouse(0x80),
                Added::Unpauseable(1),
                Added::Panel,
                Added::SetInputClass(2, 1),
                Added::Music { name: "mus_credits".into(), group: 4, restype: 8 }
            ]
        );
        assert_eq!(c.saved_input_class, 3);
        assert_eq!(c.on_panel_added(0, false).len(), 4);
        assert_eq!(c.saved_input_class, 0);
    }

    /// The constructor: page 0 shown with the page alignment and alpha 0, the counter at 1; a
    /// cell that is not a number reads 0.
    #[test]
    fn the_constructor_shows_the_first_page_hidden() {
        let (c, fx) = Credits::new(&[Some(7), None, Some(9)], "mus_credits");
        assert_eq!(c.pages, [7, 0, 9]);
        assert_eq!((c.count, c.page, c.paging, c.rising), (3, 1, true, true));
        assert_eq!(fx, [Effect::Page { strref: 7, last: false }, Effect::Alignment(0x12), Effect::Alpha(0.0)]);
        assert_eq!(c.alpha, 0.0);
    }

    /// on the last page: the scrolling mode (alignment 10, alpha 1), the interval
    /// 360 over the label's height; a single page is the last at once but gets the page alignment after.
    #[test]
    fn the_last_page_scrolls() {
        let (mut c, _) = Credits::new(&names(3), "m");
        c.page = 2;
        let fx = c.next_page();
        assert_eq!(fx, [Effect::Alignment(10), Effect::Alpha(1.0), Effect::Page { strref: 102, last: true }, Effect::Interval]);
        assert!(!c.paging);
        assert_eq!(c.page, 3);
        let (one, fx) = Credits::new(&names(1), "m");
        assert!(!one.paging);
        // first (the scrolling page and its interval), then the page alignment and alpha 0.
        assert_eq!(fx.last(), Some(&Effect::Alpha(0.0)));
        assert_eq!(fx[fx.len() - 2], Effect::Alignment(0x12));
        assert_eq!(fx[fx.len() - 3], Effect::Interval);
    }

    /// : up for a second, held to 3 s, down for a second, hidden to 2 s, then the
    /// next page; the clock keeps its remainder (minus 3 and 2 s).
    #[test]
    fn a_page_fades_in_holds_fades_out_and_gives_way() {
        let (mut c, _) = Credits::new(&names(4), "m");
        let mut none = || false;
        let fx = c.frame(0.5, false, false, true, &mut none);
        assert_eq!(fx, [Effect::Alpha(0.5)]);
        let fx = c.frame(1.0, false, false, true, &mut none);
        assert_eq!(fx, [Effect::Alpha(1.0)]);
        assert_eq!((c.clock, c.rising), (1.5, true));
        let fx = c.frame(1.5, false, false, true, &mut none);
        assert_eq!(fx, [Effect::Alpha(1.0)]);
        assert_eq!((c.clock, c.rising), (0.0, false));
        let fx = c.frame(0.25, false, false, true, &mut none);
        assert_eq!(fx, [Effect::Alpha(0.75)]);
        c.frame(1.0, false, false, true, &mut none);
        assert_eq!(c.alpha, 0.0);
        let fx = c.frame(1.0, false, false, true, &mut none);
        assert_eq!(fx, [Effect::Alpha(0.0), Effect::Page { strref: 101, last: false }]);
        assert_eq!((c.clock, c.rising, c.page), (0.25, true, 2));
    }

    /// A long frame takes whole turns off the clock: `clock -= ftol(clock / 3.0) * 3.0` while the
    /// page shows, `ftol(clock / 2.0) * 2.0` while it is hidden.
    #[test]
    fn a_long_frame_takes_whole_turns_off_the_clock() {
        let (mut c, _) = Credits::new(&names(4), "m");
        let mut none = || false;
        c.frame(7.5, false, false, true, &mut none);
        assert_eq!((c.clock, c.rising), (1.5, false));
        c.frame(4.5, false, false, true, &mut none);
        assert_eq!((c.clock, c.rising, c.page), (0.0, true, 2));
    }

    /// A paused server skips the whole update.
    #[test]
    fn nothing_while_paused() {
        let (mut c, _) = Credits::new(&names(4), "m");
        let mut none = || false;
        assert!(c.frame(5.0, true, false, true, &mut none).is_empty());
        assert_eq!(c.clock, 0.0);
    }

    /// : a scroll step each interval the clock holds, until the scroll bar says the end
    /// at the end the music's stop closes it.
    #[test]
    fn the_scroll_steps_by_the_interval_and_closes_after_the_music() {
        let (mut c, _) = Credits::new(&names(1), "m");
        c.interval = 0.5;
        let mut steps = 0;
        let mut step = || {
            steps += 1;
            steps >= 3
        };
        assert!(c.frame(0.4, false, false, true, &mut step).is_empty());
        assert_eq!(c.scroll_clock, 0.4);
        // 0.4 + 1.2 = 1.6: three steps (the third reaches the end), 0.1 left over.
        assert!(c.frame(1.2, false, false, true, &mut step).is_empty());
        assert_eq!(steps, 3);
        assert!((c.scroll_clock - 0.1).abs() < 1e-6);
        let mut never = || panic!("no step at the end");
        assert!(c.frame(1.0, false, true, true, &mut never).is_empty());
        assert_eq!(c.frame(1.0, false, true, false, &mut never), [Effect::Close]);
    }

    /// virtual method: 0x27, 0x28, 0x2d and 0x2e close on a press; nothing else does.
    #[test]
    fn the_closing_events() {
        let (c, _) = Credits::new(&names(2), "m");
        for e in [0x27, 0x28, 0x2d, 0x2e] {
            assert_eq!(c.input(e, true), [Effect::Close]);
            assert!(c.input(e, false).is_empty());
        }
        assert!(c.input(0x32, true).is_empty());
    }

    /// padding: ftol(label height / (line height * panel height / 480)) + 1 newlines
    /// on each side.
    #[test]
    fn the_scrolling_text_is_padded_by_a_screenful() {
        assert_eq!(pad_lines(392, 16, 480), 25);
        assert_eq!(pad_lines(392, 16, 720), 17);
        assert_eq!(padded(b"ab", 2), b"\n\nab\n\n");
        assert_eq!(padded(b"ab", -3), b"ab");
    }
}
