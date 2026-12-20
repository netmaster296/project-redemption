//! The game's pause as the script boxes ask for it, in redemption (CClientExoAppInternal, the game):
//!
//! So a box's pause is the game's one pause: a pause the player made himself is ended when a message box or a datapad
//! lets its pause go (their release asks for 0 whatever paused the game), while the tutorial box lets go only of a
//! pause it took.

use tsl_render::client_dialog_timing::{self as timing, DialogFields, DialogHost};

/// What SetPausedByCombat did with a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Kept for the next client frame.
    Pending,
    /// The dialog state's test refused it.
    Conversation,
    /// Another request is pending: this one is dropped.
    Busy,
    /// The game is in the asked state already.
    Same,
}

#[derive(Clone, Debug, Default)]
pub struct PauseRequests {
    pub fields: DialogFields,
}

/// What the client frame's block did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    /// TogglePauseRequest was sent: the game's pause flips.
    pub toggled: bool,
    /// The client module's area had a transition pending: nothing was asked of the server.
    pub transition: bool,
    /// GetPausedByCombat after the toggle.
    pub paused: bool,
    /// The kind kept with the request.
    pub kind: u8,
}

/// switch: the kinds the pause panel is shown for (when the game is paused).
pub fn shows_pause_panel(kind: u8) -> bool {
    matches!(kind, 1 | 4 | 5 | 7..=0xb)
}

/// The lift's host over what the viewer knows at the call: the server exists, its pause, the dialog state; the calls it
/// makes are kept. Nothing else of the trait is reached by SetPausedByCombat.
struct Host {
    paused: bool,
    dialog_state: u32,
    sound: Vec<u32>,
}

impl DialogHost for Host {
    fn server_exists(&mut self) -> bool {
        true
    }
    fn server_pause_state_player(&mut self) -> u32 {
        u32::from(self.paused)
    }
    fn gui_dialog_up(&mut self) -> u32 {
        self.dialog_state
    }
    fn gui_f102c(&mut self) -> u32 {
        0
    }
    fn pause_rumble(&mut self) {}
    fn unpause_rumble(&mut self) {}
    fn audio_pause_stack(&mut self, a: u32, _b: u32) {
        self.sound.push(a);
    }
    fn pause_snapshot_time(&mut self) -> i64 {
        0
    }
    fn server_object(&mut self, _id: u32) -> u32 {
        0
    }
    fn as_creature(&mut self, _object: u32) -> u32 {
        0
    }
    fn set_activity(&mut self, _creature: u32) {}
    fn client_object_owner(&mut self, _server_id: u32) -> Option<u32> {
        None
    }
    fn client_object_owner_of_client_id(&mut self, _id: u32) -> Option<u32> {
        None
    }
    fn participant_count(&mut self, _dialog: u32) -> i32 {
        0
    }
    fn participant(&mut self, _dialog: u32, _i: i32) -> (u32, u32) {
        (0, 0)
    }
    fn begin_participants(&mut self, _dialog: u32) -> Option<u32> {
        None
    }
}

impl PauseRequests {
    /// bit 2: a request waits for the next client frame.
    pub fn pending(&self) -> bool {
        (self.fields.flags_37c >> 2) & 1 != 0
    }

    /// CClientExoAppInternal::SetPausedByCombat with the dialog state `dialog_state` and
    /// GetPausedByCombat `paused`: what became of it and the sound engine's mode it called (2 or 0).
    pub fn ask(&mut self, on: bool, kind: u8, fourth: u32, dialog_state: u32, paused: bool) -> (Asked, Option<u32>) {
        let was_pending = self.pending();
        let mut h = Host { paused, dialog_state, sound: Vec::new() };
        timing::set_paused_by_combat(&mut h, &mut self.fields, i32::from(on), kind, fourth as i32);
        let asked = if !was_pending && self.pending() {
            Asked::Pending
        } else if !((dialog_state == 1 && !on) || kind == 13 || dialog_state == 0 || fourth == 1) {
            Asked::Conversation
        } else if was_pending {
            Asked::Busy
        } else {
            Asked::Same
        };
        (asked, h.sound.first().copied())
    }

    /// The client frame's block: None without a pending request. `paused` is
    /// GetPausedByCombat, `transition_pending` the area's.
    pub fn frame(&mut self, paused: bool, transition_pending: bool) -> Option<Applied> {
        if !self.pending() {
            return None;
        }
        self.fields.flags_37c &= !4;
        let asked = self.fields.asked != 0;
        let toggled = !transition_pending && paused != asked;
        Some(Applied { toggled, transition: transition_pending, paused: paused != toggled, kind: self.fields.asked_byte })
    }
}

/// One line for the log: what a request asked and what became of it.
pub fn asked_line(on: bool, kind: u8, fourth: u32, dialog_state: u32, asked: Asked) -> String {
    let what = format!("SetPausedByCombat({}, {kind:#x}, {fourth})", u32::from(on));
    match asked {
        Asked::Pending => format!("{what} taken: the game {} at the next client frame", if on { "pauses" } else { "goes on" }),
        Asked::Conversation => format!("{what} not taken: the in-game GUI's dialog state is {dialog_state}"),
        Asked::Busy => format!("{what} dropped: another request is pending"),
        Asked::Same => format!("{what} does nothing: the game is {} already (GetPausedByCombat)", if on { "paused" } else { "running" }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// dialog state test: a box's pause (1, 0xc, 0) is taken only out of a conversation; its release
    /// (0, 0, 0) in state 0 or 1; kind 0xd and a fourth argument 1 pass in any state. A taken pause calls
    /// a taken release.
    #[test]
    fn a_conversation_refuses_the_pause_but_not_the_release() {
        let mut p = PauseRequests::default();
        assert_eq!(p.ask(true, 0xc, 0, 1, false), (Asked::Conversation, None));
        assert_eq!(p.ask(true, 0xc, 0, 2, false).0, Asked::Conversation);
        assert!(!p.pending());
        assert_eq!(p.ask(false, 0, 0, 1, true), (Asked::Pending, Some(0)));
        let mut p = PauseRequests::default();
        assert_eq!(p.ask(false, 0, 0, 2, true).0, Asked::Conversation, "a release in a state other than 0 and 1");
        assert_eq!(p.ask(true, 0xd, 0, 1, false).0, Asked::Pending);
        let mut p = PauseRequests::default();
        assert_eq!(p.ask(true, 0xc, 1, 1, false).0, Asked::Pending);
        let mut p = PauseRequests::default();
        assert_eq!(p.ask(true, 0xc, 0, 0, false), (Asked::Pending, Some(2)));
        assert!(p.pending() && p.fields.asked == 1 && p.fields.asked_byte == 0xc && p.fields.rumble_paused == 1);
    }

    /// bit 2: a second request while one is pending is dropped; a request for the state the game is in does
    /// nothing; kind 3 leaves the sound engine alone.
    #[test]
    fn one_pending_request_and_none_for_the_same_state() {
        let mut p = PauseRequests::default();
        assert_eq!(p.ask(true, 2, 0, 0, false).0, Asked::Pending);
        assert_eq!(p.ask(false, 0, 0, 0, false).0, Asked::Busy);
        assert_eq!(p.fields.asked, 1);
        let mut p = PauseRequests::default();
        assert_eq!(p.ask(true, 2, 0, 0, true).0, Asked::Same);
        assert!(!p.pending());
        assert_eq!(p.ask(true, 3, 0, 0, false), (Asked::Pending, None));
    }

    /// The client frame's block: the toggle when the pause still differs, none with a transition pending, the pending
    /// bit cleared either way.
    #[test]
    fn the_frame_toggles_unless_a_transition_is_pending() {
        let mut p = PauseRequests::default();
        assert_eq!(p.frame(false, false), None);
        p.ask(true, 0xc, 0, 0, false);
        assert_eq!(p.frame(false, false), Some(Applied { toggled: true, transition: false, paused: true, kind: 0xc }));
        assert!(!p.pending());
        p.ask(false, 0, 0, 0, true);
        assert_eq!(p.frame(true, true), Some(Applied { toggled: false, transition: true, paused: true, kind: 0 }));
        assert!(!p.pending());
        // The game reached the asked state meanwhile (the player's own key): no toggle.
        p.ask(true, 2, 0, 0, false);
        assert_eq!(p.frame(true, false), Some(Applied { toggled: false, transition: false, paused: true, kind: 2 }));
    }

    /// switch: the pause panel for 1, 4, 5, 7.. 0xb; not for the boxes' kinds.
    #[test]
    fn the_pause_panel_kinds() {
        let shown: Vec<u8> = (0..=0xd).filter(|&k| shows_pause_panel(k)).collect();
        assert_eq!(shown, [1, 4, 5, 7, 8, 9, 10, 11]);
    }
}
