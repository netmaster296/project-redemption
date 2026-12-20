//! The game over screen (`redemption --gui gameover`; CSWGuiDeathDisplay, gameover_p) and the death
//! sequence of the main loop that puts it up (UpdateDeathSequence, the
//! global fade of ).
//!
//! The colours are the GUI's run-time globals (their initializers, and
//! store these floats); gui_menu.rs has them as GREY, DARK and NORMAL.

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{border, button, manager, panel};
use tsl_gui::world::{Mem, Res};

use crate::gui::ResHost;
use crate::gui_menu::{self, Panel};

const F_SET_EXTENT: u32 = 0x0040_e980;
const F_PANEL_ADDED: u32 = 0x0040_f3c0;

/// The constructor's delay before the buttons answer, seconds (0x3f000000).
pub const DELAY: f32 = 0.5;
/// The border colour of a button's pre-delay look, and its text's.
pub const WAITING_BORDER: [f32; 3] = gui_menu::GREY;
pub const WAITING_TEXT: [f32; 3] = gui_menu::DARK;
pub const ANSWERING_BORDER: [f32; 3] = gui_menu::DARK;
pub const ANSWERING_TEXT: [f32; 3] = gui_menu::NORMAL;

/// The loads of the constructor, in its order.
pub const LOADS: [(&str, u32); 4] = [("LBL_MESSAGE", 1), ("BTN_LASTSAVE", 1), ("BTN_LOADGAME", 1), ("BTN_QUIT", 1)];
pub const BUTTONS: [&str; 3] = ["BTN_LASTSAVE", "BTN_LOADGAME", "BTN_QUIT"];

/// The input events of virtual method: accept (0x27) and 0x2d the last save, back (0x28)
/// the quit, 0x29 the load game.
pub const EV_ACCEPT: u32 = 0x27;
pub const EV_LAST_SAVE: u32 = 0x2d;
pub const EV_QUIT: u32 = 0x28;
pub const EV_LOAD: u32 = 0x29;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    LastSave,
    LoadGame,
    Quit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    SequenceOff,
    Request(u32, u32, u32),
    ResetScreens,
    SaveListBuilt,
    /// The save list panel deleted (nothing to load, or the last save was taken from it).
    SaveListDeleted,
    /// : the death display taken off the in-game GUI (its panel removed
    /// from the manager when the argument is set; flags 0x48 &= ~0x80, then = 0x200 in 0x300).
    DeathRemoved(bool),
    /// CSWGuiManager::AddPanel(saves, 3, 1).
    SaveListAdded,
    /// The in-game GUI's message box: SetAllowCancel(0), SetCallback(0, 0, 0), the text, AddPanel(1, 1).
    MessageBox(u32),
    LastSaveLoaded,
}

pub fn handler(choice: Choice, delay: f32, saves: usize, last_save: bool) -> Vec<Effect> {
    // `if (*(float *)(param_1 + 0x720) <= 0.0)`: the delay must have run out.
    if delay > 0.0 {
        return Vec::new();
    }
    match choice {
        // : the request (1, 0, 1), the sequence off, the display removed with its panel.
        Choice::Quit => vec![Effect::Request(1, 0, 1), Effect::SequenceOff, Effect::DeathRemoved(true)],
        // and begin the same: the sequence off, (0, 0, 1), the screens reset
        // the list panel made and marked.
        Choice::LoadGame => {
            let mut out = vec![Effect::SequenceOff, Effect::Request(0, 0, 1), Effect::ResetScreens, Effect::SaveListBuilt];
            if saves < 1 {
                out.push(Effect::SaveListDeleted);
            } else {
                out.push(Effect::DeathRemoved(true));
                out.push(Effect::SaveListAdded);
            }
            out
        }
        Choice::LastSave => {
            let mut out = vec![Effect::SequenceOff, Effect::Request(0, 0, 1), Effect::ResetScreens, Effect::SaveListBuilt];
            if saves < 1 {
                out.push(Effect::SaveListDeleted);
            } else if !last_save {
                // The panel is deleted and the message "0xa5fb" put up where the death display is.
                out.push(Effect::SaveListDeleted);
                out.push(Effect::MessageBox(0xa5fb));
            } else {
                out.push(Effect::LastSaveLoaded);
                out.push(Effect::SaveListDeleted);
                out.push(Effect::DeathRemoved(false));
            }
            out
        }
    }
}

/// virtual method's mapping: only while says input is live, and only for a
/// press (`param_2!= 0`).
pub fn choice_of(event: u32, pressed: bool, input_live: bool) -> Option<Choice> {
    if !input_live || !pressed {
        return None;
    }
    match event {
        EV_ACCEPT | EV_LAST_SAVE => Some(Choice::LastSave),
        EV_QUIT => Some(Choice::Quit),
        EV_LOAD => Some(Choice::LoadGame),
        _ => None,
    }
}

/// The panel of gameover_p with its timer.
pub struct Death {
    pub p: Panel,
    /// this.
    pub delay: f32,
    /// Whether virtual method has already given the buttons their answering look.
    pub answering: bool,
    /// The effects of the handlers run, for the log and the caller.
    pub done: Vec<Effect>,
}

impl Death {
    /// The constructor.
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<Death> {
        let p = gui_menu::build(w, "gameover_p", &LOADS)?;
        let d = Death { p, delay: DELAY, answering: false, done: Vec::new() };
        for tag in BUTTONS {
            d.look(w, tag, WAITING_BORDER, WAITING_TEXT)?;
        }
        Ok(d)
    }

    /// A button's border colour written straight and the text's default colour set
    /// (CSWGuiTextParams::SetDefaultColor: the default colour, then the colour).
    fn look(&self, w: &mut MemWorld<ResHost>, tag: &str, border_colour: [f32; 3], text: [f32; 3]) -> Res<()> {
        let Some(c) = self.p.get(tag) else { return Ok(()) };
        let at = c + button::BORDER + border::COLOR;
        for (i, v) in border_colour.iter().enumerate() {
            w.wf32(at + 4 * i as u32, *v)?;
        }
        gui_menu::set_default_color(w, &self.p, tag, text)
    }

    pub fn added(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let m = w.manager;
        let e = gui_menu::extent_of(w, self.p.panel + panel::EXTENT)?;
        let (width, height) = (i32::from(w.r16(m + manager::WIDTH)? as i16), i32::from(w.r16(m + manager::HEIGHT)? as i16));
        let at = gui_menu::put_extent(w, [width / 2 - e[2] / 2, height / 2 - e[3] / 2, e[2], e[3]])?;
        w.tcall(F_SET_EXTENT, self.p.panel, &[at])?;
        w.reset_scratch();
        // ... then CSWGuiPanel::virtual method, the base OnPanelAdded.
        w.tcall(F_PANEL_ADDED, self.p.panel, &[])?;
        w.reset_scratch();
        Ok(())
    }

    /// virtual method: the delay less `dt`; below 0 the buttons answer.
    pub fn frame(&mut self, w: &mut MemWorld<ResHost>, dt: f32) -> Res<()> {
        self.delay -= dt;
        if self.delay < 0.0 {
            for tag in BUTTONS {
                self.look(w, tag, ANSWERING_BORDER, ANSWERING_TEXT)?;
            }
            self.answering = true;
        }
        Ok(())
    }

    /// The handler for `choice` with the list the caller found (its saves, whether the last one
    /// is there), recorded in `done`.
    pub fn choose(&mut self, choice: Choice, saves: usize, last_save: bool) -> Vec<Effect> {
        let effects = handler(choice, self.delay, saves, last_save);
        self.done.extend(effects.iter().cloned());
        effects
    }
}

// --- the main loop's death sequence -------------------------------------------------------------

/// StartGlobalFade's arguments for the death: fade out (0), after 12 s
/// for 1 s (0x3f800000), to black.
pub const DEATH_FADE: crate::loadbar::Fade = crate::loadbar::Fade { fade_in: false, wait: 12.0, length: 1.0 };
/// (the key event's): a fade out at once over half a second (0, 0, 0x3f000000).
pub const KEY_FADE: crate::loadbar::Fade = crate::loadbar::Fade { fade_in: false, wait: 0.0, length: 0.5 };

#[cfg(test)]
use crate::death_sequence::DeathSequence;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_constructor_loads_four_controls_and_greys_the_buttons() {
        assert_eq!(LOADS.map(|l| l.0), ["LBL_MESSAGE", "BTN_LASTSAVE", "BTN_LOADGAME", "BTN_QUIT"]);
        assert_eq!(WAITING_BORDER, [0.4, 0.4, 0.3]);
        assert_eq!(WAITING_TEXT, [0.05, 0.35, 0.27]);
        assert_eq!(ANSWERING_BORDER, WAITING_TEXT);
        assert_eq!(ANSWERING_TEXT, [0.1, 0.7, 0.55]);
        assert_eq!(DELAY, 0.5);
    }

    /// virtual method: 0x27 and 0x2d the last save, 0x28 the quit, 0x29 the load game; nothing
    /// without live input or on a release.
    #[test]
    fn the_input_events_choose() {
        assert_eq!(choice_of(0x27, true, true), Some(Choice::LastSave));
        assert_eq!(choice_of(0x2d, true, true), Some(Choice::LastSave));
        assert_eq!(choice_of(0x28, true, true), Some(Choice::Quit));
        assert_eq!(choice_of(0x29, true, true), Some(Choice::LoadGame));
        assert_eq!(choice_of(0x2a, true, true), None);
        assert_eq!(choice_of(0x27, false, true), None);
        assert_eq!(choice_of(0x27, true, false), None);
    }

    /// The handlers refuse while the delay is above 0 (`<= 0.0` passes, so 0 itself does).
    #[test]
    fn nothing_answers_before_the_delay_has_run_out() {
        for c in [Choice::LastSave, Choice::LoadGame, Choice::Quit] {
            assert!(handler(c, 0.5, 3, true).is_empty());
            assert!(handler(c, 0.001, 3, true).is_empty());
            assert!(!handler(c, 0.0, 3, true).is_empty());
            assert!(!handler(c, -0.1, 3, true).is_empty());
        }
    }

    /// : the request (1, 0, 1), the sequence off, the display removed with its panel.
    #[test]
    fn quit_asks_to_leave() {
        assert_eq!(handler(Choice::Quit, -1.0, 0, false), [Effect::Request(1, 0, 1), Effect::SequenceOff, Effect::DeathRemoved(true)]);
    }

    /// : the list built; none in it, it is deleted and the death screen stays; some
    /// the display goes and the list panel is added at layer 3.
    #[test]
    fn load_game_opens_the_list_when_there_are_saves() {
        use Effect::*;
        assert_eq!(handler(Choice::LoadGame, 0.0, 0, false), [SequenceOff, Request(0, 0, 1), ResetScreens, SaveListBuilt, SaveListDeleted]);
        assert_eq!(handler(Choice::LoadGame, 0.0, 4, false), [SequenceOff, Request(0, 0, 1), ResetScreens, SaveListBuilt, DeathRemoved(true), SaveListAdded]);
    }

    /// : no saves, nothing; saves but no last one, the message 0xa5fb; the last one
    /// there, it is loaded and the display goes without removing a panel.
    #[test]
    fn last_save_loads_it_or_says_there_is_none() {
        use Effect::*;
        assert_eq!(handler(Choice::LastSave, 0.0, 0, false), [SequenceOff, Request(0, 0, 1), ResetScreens, SaveListBuilt, SaveListDeleted]);
        assert_eq!(handler(Choice::LastSave, 0.0, 2, false), [SequenceOff, Request(0, 0, 1), ResetScreens, SaveListBuilt, SaveListDeleted, MessageBox(0xa5fb)]);
        assert_eq!(handler(Choice::LastSave, 0.0, 2, true), [SequenceOff, Request(0, 0, 1), ResetScreens, SaveListBuilt, LastSaveLoaded, SaveListDeleted, DeathRemoved(false)]);
    }

    #[test]
    fn the_fades_match_expected() {
        assert_eq!((DEATH_FADE.fade_in, DEATH_FADE.wait, DEATH_FADE.length), (false, 12.0, 1.0));
        assert_eq!((KEY_FADE.fade_in, KEY_FADE.wait, KEY_FADE.length), (false, 0.0, 0.5));
    }

    /// UpdateDeathSequence: nothing accumulates until the sequence is on; the timer is read every
    /// call; the first update after sets the rate -ln(t / 4) / 0.8 and not again.
    #[test]
    fn the_sequence_counts_seconds_and_sets_the_rate_once() {
        let mut s = DeathSequence::default();
        s.update(1000);
        assert_eq!((s.last_ms, s.elapsed, s.rate), (1000, 0.0, 0.0));
        s.set(true);
        s.update(1016);
        assert_eq!(s.elapsed, 0.016);
        let want = (-(f64::from(0.016f32) / 4.0).ln() / 0.8) as f32;
        assert!((s.rate - want).abs() < 1e-5, "{} {}", s.rate, want);
        assert!(s.rate > 6.0 && s.rate < 7.0, "{}", s.rate);
        let rate = s.rate;
        s.update(2016);
        assert_eq!(s.elapsed, (0.016f32 as f64 + 1.0) as f32);
        assert_eq!(s.rate, rate);
        assert!(!s.first);
        // The timer wraps in 32 bits.
        s.update(u32::MAX);
        s.update(5);
        assert!(s.elapsed > 1.0);
        s.set(false);
        let before = s.elapsed;
        s.update(10_000);
        assert_eq!(s.elapsed, before);
    }

    /// Over the install: the panel as the constructor builds it has the four controls, the buttons
    /// grey; after the delay they take the answering look; added, it is centred on the window.
    #[test]
    fn the_panel_greys_then_answers_and_is_centred() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("world");
        let mut d = Death::new(&mut w).expect("death");
        for tag in LOADS.map(|l| l.0) {
            assert!(d.p.get(tag).is_some(), "{tag}");
        }
        let colour = |w: &mut MemWorld<ResHost>, d: &Death, tag: &str| {
            let c = d.p.get(tag).unwrap();
            let b = c + button::BORDER + border::COLOR;
            (w.rf32(b).unwrap(), w.rf32(b + 4).unwrap(), w.rf32(b + 8).unwrap())
        };
        assert_eq!(colour(&mut w, &d, "BTN_QUIT"), (0.4, 0.4, 0.3));
        d.frame(&mut w, 0.25).unwrap();
        assert!(!d.answering);
        assert_eq!(colour(&mut w, &d, "BTN_QUIT"), (0.4, 0.4, 0.3));
        d.frame(&mut w, 0.3).unwrap();
        assert!(d.answering);
        assert_eq!(colour(&mut w, &d, "BTN_LASTSAVE"), (0.05, 0.35, 0.27));
        d.added(&mut w).unwrap();
        let e = gui_menu::extent_of(&mut w, d.p.panel + panel::EXTENT).unwrap();
        assert_eq!((e[0], e[1]), (1280 / 2 - e[2] / 2, 720 / 2 - e[3] / 2), "{e:?}");
    }
}
