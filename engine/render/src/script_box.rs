//! The two boxes a script raises with DisplayMessageBox and DisplayDatapad: the in-game GUI's message box (CGuiInGame
//! a plain CSWGuiMessageBox on confirm_p) and its datapad box (CSWGuiMessageBox's second constructor:
//! datapad_p, the datapad flag ). The handlers, in the game's order:

use tsl_render::message_box::{self as mb, MessageBox};

use crate::tutorial_window::Act;

/// Which of the two boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Message,
    Datapad,
}

/// The message text's alignment and font DisplayDatapad sets before its text (CSWGuiTextParams::SetAlignment(9)
pub const DATAPAD_ALIGNMENT: u32 = 9;
pub const DATAPAD_FONT: &str = "fnt_d16x16";

/// One box's state.
#[derive(Clone, Debug)]
pub struct ScriptBox {
    pub mbox: MessageBox,
    /// The text as the box shows it (before ParseStr for the message box's strref: the caller parses).
    pub strref: Option<u32>,
    pub text: Vec<u8>,
    /// resref (the message box's icon).
    pub icon: String,
    /// In the GUI manager.
    pub up: bool,
}

impl ScriptBox {
    pub fn new(which: Which) -> ScriptBox {
        let mbox = MessageBox { datapad: which == Which::Datapad, ..MessageBox::default() };
        ScriptBox { mbox, strref: None, text: Vec::new(), icon: String::new(), up: false }
    }

    /// DisplayMessageBox's calls on the box.
    pub fn show_message(&mut self, strref: i32, icon: &str) -> Vec<Act> {
        self.mbox.set_allow_cancel(0);
        self.mbox.set_callback(0, 0, 0);
        self.mbox.set_icon(!icon.is_empty());
        self.icon = icon.to_string();
        self.strref = Some(strref as u32);
        self.text.clear();
        self.mbox.paused = true;
        let mut acts = vec![Act::Pause(true)];
        acts.push(if self.up { Act::Refresh } else { Act::Add });
        self.up = true;
        acts
    }

    /// DisplayDatapad's calls on the box, the item's text already read (GetString(0, 0)).
    pub fn show_datapad(&mut self, text: Vec<u8>) -> Vec<Act> {
        self.mbox.set_allow_cancel(0);
        self.strref = None;
        self.text = text;
        self.mbox.set_callback(0, 0, 0);
        let mut acts = vec![if self.up { Act::Refresh } else { Act::Add }];
        self.up = true;
        acts.push(Act::Pause(true));
        acts
    }

    /// An input event for the box.
    pub fn input(&mut self, event: u32) -> Vec<Act> {
        if !self.up {
            return Vec::new();
        }
        let out = self.mbox.input(event, 1);
        if out.is_empty() {
            if event == 0x27 {
                return self.input(mb::EV_OK_BUTTON);
            }
            return vec![Act::Note(format!("event {event:#x} does nothing on the box (not one of its events)"))];
        }
        let mut acts = Vec::new();
        for e in out {
            match e {
                mb::Effect::PlayGuiSound(row) => acts.push(Act::Sound(row)),
                mb::Effect::Unpause => acts.push(Act::Pause(false)),
                mb::Effect::SetToDestroy => {}
                _ => {}
            }
        }
        // The manager takes the panel off (setToDestroy_'s bits): virtual method.
        self.up = false;
        acts.push(Act::Remove);
        for e in self.mbox.panel_removed() {
            if e == mb::Effect::Unpause {
                acts.push(Act::Pause(false));
            }
        }
        acts.push(Act::Note(format!("answered OK by event {event:#x} (CSWGuiMessageBox::virtual method)")));
        acts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(acts: &[Act]) -> Vec<Act> {
        acts.iter().filter(|a| !matches!(a, Act::Note(_))).cloned().collect()
    }

    /// : no Cancel, no callback, the icon's flag from a non-empty resref, the pause taken ( and
    /// SetPausedByCombat(1, 0xc, 0)), the panel added; a second call changes the box in place.
    #[test]
    fn display_message_box_pauses_and_shows() {
        let mut b = ScriptBox::new(Which::Message);
        let acts = b.show_message(1234, "i_datapad");
        assert_eq!(kinds(&acts), [Act::Pause(true), Act::Add]);
        assert_eq!((b.mbox.shown().ok, b.mbox.shown().cancel, b.mbox.shown().icon), (true, false, true));
        assert!(b.mbox.paused && b.up);
        assert_eq!((b.mbox.target, b.mbox.function), (0, 0));
        assert_eq!(kinds(&b.show_message(5, "")), [Act::Pause(true), Act::Refresh]);
        assert!(!b.mbox.shown().icon);
    }

    /// The message box lets its pause go when the manager takes it off, after the sound.
    #[test]
    fn the_message_box_lets_the_pause_go_when_it_is_taken_off() {
        let mut b = ScriptBox::new(Which::Message);
        b.show_message(1234, "");
        assert_eq!(kinds(&b.input(0x27)), [Act::Sound(0), Act::Remove, Act::Pause(false)]);
        assert!(!b.up && !b.mbox.paused);
        // Escape (back) answers OK too: no Cancel is allowed.
        let mut b = ScriptBox::new(Which::Message);
        b.show_message(1, "");
        assert!(b.input(0x28).contains(&Act::Remove));
        // Another event does nothing.
        let mut b = ScriptBox::new(Which::Message);
        b.show_message(1, "");
        assert!(kinds(&b.input(0x31)).is_empty());
        assert!(b.up);
    }

    #[test]
    fn the_datapad_lets_its_pause_go_at_the_answer() {
        let mut b = ScriptBox::new(Which::Datapad);
        assert_eq!(kinds(&b.show_datapad(b"text".to_vec())), [Act::Add, Act::Pause(true)]);
        assert!(!b.mbox.paused);
        assert_eq!(kinds(&b.input(mb::EV_OK_BUTTON)), [Act::Sound(0), Act::Pause(false), Act::Remove]);
    }
}
