//! The game window losing and getting back the focus: DeactivateRenderWindow and
//! ActivateRenderWindow, step by step with the game.

/// Whether the standalone pauses the game while its window is in the background. Off unless asked
/// for. `env` is `TSL_FOCUS_PAUSE` when it is set: "1" turns the pause on and "0" off, whatever the
/// rest says (a test session's switch). Otherwise the `--focus-pause` flag or the ini's
/// `[Game Options] PauseOnFocusLoss`, non-zero, turns it on.
pub fn pause_setting(env: Option<&str>, flag: bool, ini: bool) -> bool {
    match env {
        Some("0") => false,
        Some("1") => true,
        _ => flag || ini,
    }
}

/// The globals the two functions keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    /// : the window is active (1 from the start).
    pub active: u32,
    /// The app manager's : the server's pause state 2 when the focus went.
    pub paused_before: u32,
}

impl Default for State {
    fn default() -> State {
        State { active: 1, paused_before: 0 }
    }
}

/// The calls the two make.
pub trait Host {
    /// isn't null: the sound engine is up.
    fn sound(&mut self) -> bool;
    /// on it.
    fn sound_focus(&mut self, code: u32, arg: u32);
    /// The app manager's +8 isn't null: there is a server.
    fn server(&mut self) -> bool;
    /// CServerExoApp::GetPauseState(2) and SetPauseState(2, on).
    fn get_pause_state(&mut self, kind: u32) -> u32;
    fn set_pause_state(&mut self, kind: u32, on: u32);
    /// CClientExoApp::SetInputActive(on, 0).
    fn set_input_active(&mut self, on: u32, b: u32);
    fn gamma(&mut self) -> f32;
    fn set_gamma(&mut self, gamma: f32);
}

pub const SOUND_FOCUS_LOST: u32 = 5;
pub const SOUND_FOCUS_BACK: u32 = 6;
/// The server's pause kind the focus uses.
pub const FOCUS_PAUSE: u32 = 2;

/// DeactivateRenderWindow.
pub fn deactivate(s: &mut State, host: &mut dyn Host, arg: u32) {
    if host.sound() {
        host.sound_focus(SOUND_FOCUS_LOST, arg);
    }
    if s.active == 0 {
        return;
    }
    if host.server() {
        let was = host.get_pause_state(FOCUS_PAUSE);
        s.paused_before = was;
        if was == 0 {
            host.set_pause_state(FOCUS_PAUSE, 1);
        }
    }
    host.set_input_active(0, 0);
    s.active = 0;
}

/// ActivateRenderWindow.
pub fn activate(s: &mut State, host: &mut dyn Host) {
    if s.active != 0 {
        return;
    }
    s.active = 1;
    if host.server() && s.paused_before == 0 {
        host.set_pause_state(FOCUS_PAUSE, 0);
    }
    host.set_input_active(1, 0);
    if host.sound() {
        host.sound_focus(SOUND_FOCUS_BACK, 0);
    }
    let g = f32::from_bits(tsl_gui::fpu::x87_copy(host.gamma().to_bits()));
    host.set_gamma(g);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Calls {
        log: Vec<String>,
        sound: bool,
        server: bool,
        paused: u32,
    }

    impl Host for Calls {
        fn sound(&mut self) -> bool {
            self.sound
        }
        fn sound_focus(&mut self, code: u32, arg: u32) {
            self.log.push(format!("sound {code} {arg}"));
        }
        fn server(&mut self) -> bool {
            self.server
        }
        fn get_pause_state(&mut self, kind: u32) -> u32 {
            self.log.push(format!("get pause {kind}"));
            self.paused
        }
        fn set_pause_state(&mut self, kind: u32, on: u32) {
            self.log.push(format!("set pause {kind} {on}"));
        }
        fn set_input_active(&mut self, on: u32, b: u32) {
            self.log.push(format!("input {on} {b}"));
        }
        fn gamma(&mut self) -> f32 {
            1.25
        }
        fn set_gamma(&mut self, gamma: f32) {
            self.log.push(format!("gamma {gamma}"));
        }
    }

    /// DeactivateRenderWindow then ActivateRenderWindow: the pause state 2 kept
    /// the game paused and let go, the input off and on, the sound engine told 5 and 6, the gamma.
    #[test]
    fn the_focus_lost_pauses_and_the_focus_back_lets_go() {
        let mut h = Calls { sound: true, server: true, ..Calls::default() };
        let mut s = State::default();
        deactivate(&mut s, &mut h, 9);
        assert_eq!(s, State { active: 0, paused_before: 0 });
        // A second loss tells the sound engine again and nothing else.
        deactivate(&mut s, &mut h, 4);
        activate(&mut s, &mut h);
        activate(&mut s, &mut h);
        assert_eq!(s.active, 1);
        assert_eq!(h.log, ["sound 5 9", "get pause 2", "set pause 2 1", "input 0 0", "sound 5 4", "set pause 2 0", "input 1 0", "sound 6 0", "gamma 1.25"]);
    }

    /// A game already paused by the focus kind keeps that pause when the focus comes back; without a
    /// server or a sound engine only the input and the gamma are touched.
    #[test]
    fn a_pause_already_on_is_kept() {
        let mut h = Calls { server: true, paused: 1, ..Calls::default() };
        let mut s = State::default();
        deactivate(&mut s, &mut h, 0);
        activate(&mut s, &mut h);
        assert_eq!(h.log, ["get pause 2", "input 0 0", "input 1 0", "gamma 1.25"]);
        let mut h = Calls::default();
        let mut s = State::default();
        deactivate(&mut s, &mut h, 0);
        activate(&mut s, &mut h);
        assert_eq!(h.log, ["input 0 0", "input 1 0", "gamma 1.25"]);
    }

    #[test]
    fn the_pause_is_a_setting_and_off_by_default() {
        // nothing said: the game runs on in the background
        assert!(!pause_setting(None, false, false));
        // the flag or the ini key turns it on
        assert!(pause_setting(None, true, false));
        assert!(pause_setting(None, false, true));
        // the environment decides when it says 0 or 1, and says nothing otherwise
        assert!(!pause_setting(Some("0"), true, true));
        assert!(pause_setting(Some("1"), false, false));
        assert!(!pause_setting(Some(""), false, false));
        assert!(pause_setting(Some("yes"), true, false));
    }
}
