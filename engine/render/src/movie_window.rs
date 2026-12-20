//! The movie window's rules and CExoMoviePlayerInternal's small state functions, step by step with
//! the game:
//!
//! - and, the black fade panel around a movie (over tsl-gui's `World`: the
//! CSWGuiFade made once, added to the GUI manager at alpha 1 with a frame drawn, then alpha 0 and
//! removed).

/// The fields' offsets in CExoMoviePlayerInternal.
pub mod off {
    /// The thread's quit word (the thread ends when it is set after its wait).
    pub const QUIT: u32 = 0x00;
    /// The movie thread's event (SetEvent).
    pub const EVENT: u32 = 0x04;
    /// The movie list: a CExoArrayList<CExoString>.
    pub const LIST_DATA: u32 = 0x08;
    pub const LIST_COUNT: u32 = 0x0c;
    /// The movie is to end (the loop ends it on 1).
    pub const CANCEL: u32 = 0x14;
    /// CancelMovie's first argument: the whole list.
    pub const CANCEL_LIST: u32 = 0x18;
    /// A pause was asked, and of which kind.
    pub const PAUSE: u32 = 0x1c;
    pub const PAUSE_KIND: u32 = 0x20;
    /// Set: the focus lost does not pause the movie.
    pub const KEEP_ON_FOCUS: u32 = 0x24;
    /// 1 while a movie plays.
    pub const STATE: u32 = 0x30;
    /// The movie thread.
    pub const THREAD: u32 = 0x38;
    /// The Bink handle (0: none).
    pub const BINK: u32 = 0x48;
    /// The BinkBuffer (0: none) and the child window.
    pub const BUFFER: u32 = 0x4c;
    pub const WINDOW: u32 = 0x50;
    /// Set to 0 by InitializeMovie.
    pub const WORD_60: u32 = 0x60;
    /// Bink is paused.
    pub const PAUSED: u32 = 0x64;
    /// The movie's place in the window (BinkBufferSetOffset).
    pub const X: u32 = 0x84;
    pub const Y: u32 = 0x88;
    /// PlayMoviesAsync's second argument.
    pub const ASYNC_ARG: u32 = 0x8c;
    pub const FLAGS_DATA: u32 = 0x90;
    pub const FLAGS_COUNT: u32 = 0x94;
    /// The movie may be skipped.
    pub const SKIPPABLE: u32 = 0x9c;
    /// The movie's name: a CExoString, not in `ALL` (the hosts hold it).
    pub const NAME: u32 = 0x68;
    /// The fields above, in order (a block's words to `Internal` and back).
    pub const ALL: [u32; 22] = [QUIT, EVENT, LIST_DATA, LIST_COUNT, CANCEL, CANCEL_LIST, PAUSE, PAUSE_KIND, KEEP_ON_FOCUS, STATE, THREAD, BINK, BUFFER, WINDOW, WORD_60, PAUSED, X, Y, ASYNC_ARG, FLAGS_DATA, FLAGS_COUNT, SKIPPABLE];
}

/// CExoMoviePlayerInternal's fields these functions use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Internal {
    pub quit: u32,
    pub event: u32,
    pub list_data: u32,
    pub list_count: u32,
    pub cancel: u32,
    pub cancel_list: u32,
    pub pause: u32,
    pub pause_kind: u32,
    pub keep_on_focus: u32,
    pub state: u32,
    pub thread: u32,
    pub bink: u32,
    pub buffer: u32,
    pub window: u32,
    pub word_60: u32,
    pub paused: u32,
    pub x: u32,
    pub y: u32,
    pub async_arg: u32,
    pub flags_data: u32,
    pub flags_count: u32,
    pub skippable: u32,
}

impl Internal {
    /// The fields in `off::ALL`'s order.
    pub fn words(&self) -> [u32; 22] {
        [
            self.quit, self.event, self.list_data, self.list_count, self.cancel, self.cancel_list, self.pause, self.pause_kind, self.keep_on_focus, self.state, self.thread, self.bink, self.buffer, self.window,
            self.word_60, self.paused, self.x, self.y, self.async_arg, self.flags_data, self.flags_count, self.skippable,
        ]
    }

    pub fn from_words(w: [u32; 22]) -> Internal {
        Internal {
            quit: w[0],
            event: w[1],
            list_data: w[2],
            list_count: w[3],
            cancel: w[4],
            cancel_list: w[5],
            pause: w[6],
            pause_kind: w[7],
            keep_on_focus: w[8],
            state: w[9],
            thread: w[10],
            bink: w[11],
            buffer: w[12],
            window: w[13],
            word_60: w[14],
            paused: w[15],
            x: w[16],
            y: w[17],
            async_arg: w[18],
            flags_data: w[19],
            flags_count: w[20],
            skippable: w[21],
        }
    }
}

/// What the functions call outside the movie player.
pub trait Host {
    /// _BinkPause@8 (the handle, 1 to pause, 0 to go on).
    fn bink_pause(&mut self, bink: u32, pause: u32);
    /// SetThreadPriority (the thread, the priority).
    fn set_thread_priority(&mut self, thread: u32, priority: u32);
    /// SetEvent.
    fn set_event(&mut self, event: u32);
    /// DefWindowProcA.
    fn def_window_proc(&mut self, hwnd: u32, msg: u32, wparam: u32, lparam: u32) -> u32;
    /// PostMessageA.
    fn post_message(&mut self, hwnd: u32, msg: u32, wparam: u32, lparam: u32);
    fn focus_lost(&mut self);
    fn focus_back(&mut self);
    /// CClientOptions : the mouse buttons swapped (the right one skips).
    fn buttons_swapped(&mut self) -> bool;
    /// The game's window.
    fn game_window(&mut self) -> u32;
    /// = 1: the game is closing.
    fn closing(&mut self);
    /// : the movie window moved over the game's client area and shown (message 0x408).
    fn place_window(&mut self, lparam: u32);
    /// The message's block given back (operator delete).
    fn free(&mut self, block: u32);
}

pub const WM_ACTIVATEAPP: u32 = 0x1c;
pub const WM_KEYDOWN: u32 = 0x100;
pub const WM_SYSKEYDOWN: u32 = 0x104;
pub const WM_SYSKEYUP: u32 = 0x105;
pub const WM_LBUTTONDOWN: u32 = 0x201;
pub const WM_LBUTTONUP: u32 = 0x202;
pub const WM_LBUTTONDBLCLK: u32 = 0x203;
pub const WM_RBUTTONDOWN: u32 = 0x204;
pub const WM_RBUTTONUP: u32 = 0x205;
pub const WM_RBUTTONDBLCLK: u32 = 0x206;
pub const WM_CLOSE: u32 = 0x10;
/// The player's own messages: a block to free, and the window to place (then free).
pub const WM_MOVIE_FREE: u32 = 0x407;
pub const WM_MOVIE_PLACE: u32 = 0x408;
pub const VK_ESCAPE: u32 = 0x1b;
pub const VK_RETURN: u32 = 0x0d;
pub const VK_F4: u32 = 0x73;
/// lParam's context code (Alt held) of WM_SYSKEYDOWN and WM_SYSKEYUP.
pub const ALT_DOWN: u32 = 0x2000_0000;

/// (kind): a pause asked; the kind kept unless none was or this one is 1.
pub fn pause_request(m: &mut Internal, kind: u32) {
    m.pause = 1;
    if m.pause_kind == 0 || kind == 1 {
        m.pause_kind = kind;
    }
}

/// CExoMoviePlayerInternal::CancelMovie: the movie ends when forced or when
/// it plays and may be skipped; the list's flag is set either way.
pub fn cancel_movie(m: &mut Internal, list: u32, force: u32) {
    if force != 0 || (m.state == 1 && m.skippable != 0) {
        m.cancel = 1;
    }
    m.cancel_list = list;
}

/// : Bink paused (once).
pub fn pause(m: &mut Internal, host: &mut dyn Host) {
    if m.bink != 0 && m.paused == 0 {
        m.paused = 1;
        host.bink_pause(m.bink, m.paused);
    }
}

/// : Bink going on (once).
pub fn resume(m: &mut Internal, host: &mut dyn Host) {
    if m.bink != 0 && m.paused == 1 {
        m.paused = 0;
        host.bink_pause(m.bink, m.paused);
    }
}

/// CExoMoviePlayerInternal::RestartMoviesAsync: the thread's priority (twice, normal), the
/// state 1, the thread woken.
pub fn restart_async(m: &mut Internal, host: &mut dyn Host) {
    host.set_thread_priority(m.thread, 0);
    host.set_thread_priority(m.thread, 0);
    m.state = 1;
    host.set_event(m.event);
}

/// the movie window's procedure. `movie` is (None before the player
/// exists). Alt+F4 with no player reads through null in the engine: here the cancel is skipped.
pub fn window_proc(movie: Option<&mut Internal>, host: &mut dyn Host, hwnd: u32, msg: u32, wparam: u32, lparam: u32) -> u32 {
    match msg {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => return 0,
        WM_ACTIVATEAPP => {
            if wparam == 0 {
                if let Some(m) = movie
                    && m.keep_on_focus == 0
                {
                    pause_request(m, 0);
                    pause(m, host);
                    host.focus_lost();
                }
            } else {
                host.focus_back();
            }
        }
        WM_KEYDOWN => {
            if wparam == VK_ESCAPE
                && let Some(m) = movie
            {
                cancel_movie(m, 0, 0);
            }
        }
        WM_SYSKEYDOWN => {
            if wparam == VK_F4 && lparam & ALT_DOWN != 0 && host.game_window() != 0 {
                host.closing();
                if let Some(m) = movie {
                    cancel_movie(m, 1, 1);
                }
                let window = host.game_window();
                host.post_message(window, WM_CLOSE, 0, 0);
            }
        }
        WM_SYSKEYUP => {
            if wparam == VK_RETURN
                && lparam & ALT_DOWN != 0
                && let Some(m) = movie
            {
                pause_request(m, 0);
                pause(m, host);
                return 0;
            }
        }
        WM_LBUTTONUP => {
            if let Some(m) = movie
                && !host.buttons_swapped()
            {
                cancel_movie(m, 0, 0);
            }
            return 0;
        }
        WM_RBUTTONUP => {
            if let Some(m) = movie
                && host.buttons_swapped()
            {
                cancel_movie(m, 0, 0);
            }
            return 0;
        }
        WM_MOVIE_FREE => {
            host.free(lparam);
            return 0;
        }
        WM_MOVIE_PLACE => {
            host.place_window(lparam);
            host.free(lparam);
            return 0;
        }
        _ => {}
    }
    host.def_window_proc(hwnd, msg, wparam, lparam)
}


pub const LOCK: u32 = 0x0073_9cf0;
pub const UNLOCK: u32 = 0x0073_9d10;
pub const LOCK_AT: u32 = 0x40;
pub const FADE: u32 = 0x44;
pub const FADE_SIZE: u32 = 0x1c4;
pub const FADE_CTOR: u32 = 0x007b_c600;
pub const GET_SW_GUI_MANAGER: u32 = 0x0073_fea0;
pub const UPDATE_SCREEN: u32 = 0x0040_9ed0;
pub const FADE_ALPHA: u32 = 0x50;
pub const FADE_COLOR: u32 = 0x54;
/// One frame: 1/30 s.
pub const FRAME_SECONDS: f32 = 0.033_333_335;

use tsl_gui::world::{Mem, Res, World};

fn sw_gui_manager(w: &mut dyn World) -> Res<u32> {
    let apps = w.r32(tsl_gui::addr::APP_MANAGER)?;
    let app = w.r32(apps.wrapping_add(4))?;
    w.tcall(GET_SW_GUI_MANAGER, app, &[])
}

/// (the player): under the player's lock, the fade panel made the first time (black:
/// its colour 0, 0, 0), added to the GUI manager as modal and full screen with its sound, its alpha 1
/// (SetAlpha's clamp of 1 to 0.. 1, inlined), and one frame drawn (UpdateScreen) so the screen is
/// black before the movie's window shows.
pub fn fade_in(w: &mut dyn World, this: u32) -> Res<()> {
    w.tcall(LOCK, this + LOCK_AT, &[])?;
    if w.r32(this + FADE)? == 0 {
        let block = w.ccall(tsl_gui::addr::OPERATOR_NEW, &[FADE_SIZE])?;
        let fade = if block != 0 {
            let m = sw_gui_manager(w)?;
            w.tcall(FADE_CTOR, block, &[m])?
        } else {
            0
        };
        w.w32(this + FADE, fade)?;
        let fade = w.r32(this + FADE)?;
        for k in 0..3 {
            w.wf32(fade + FADE_COLOR + 4 * k, 0.0)?;
        }
    }
    let apps = w.r32(tsl_gui::addr::APP_MANAGER)?;
    let app = w.r32(apps.wrapping_add(4))?;
    let fade = w.r32(this + FADE)?;
    let m = w.tcall(GET_SW_GUI_MANAGER, app, &[])?;
    w.tcall(tsl_gui::funcs::manager::F_MANAGER_ADD_PANEL, m, &[fade, 3, 1])?;
    let fade = w.r32(this + FADE)?;
    w.wf32(fade + FADE_ALPHA, 1.0)?;
    w.ccall(UPDATE_SCREEN, &[FRAME_SECONDS.to_bits(), 0, 1])?;
    w.tcall(UNLOCK, this + LOCK_AT, &[])?;
    Ok(())
}

/// (the player): under the lock, the fade panel's alpha 0 (SetAlpha's clamp of 0) and
/// the panel off the GUI manager (kept for the next movie).
pub fn fade_out(w: &mut dyn World, this: u32) -> Res<()> {
    w.tcall(LOCK, this + LOCK_AT, &[])?;
    if w.r32(this + FADE)? != 0 {
        let fade = w.r32(this + FADE)?;
        w.wf32(fade + FADE_ALPHA, 0.0)?;
        let apps = w.r32(tsl_gui::addr::APP_MANAGER)?;
        let app = w.r32(apps.wrapping_add(4))?;
        let fade = w.r32(this + FADE)?;
        let m = w.tcall(GET_SW_GUI_MANAGER, app, &[])?;
        w.tcall(tsl_gui::funcs::manager::F_MANAGER_REMOVE_PANEL, m, &[fade])?;
    }
    w.tcall(UNLOCK, this + LOCK_AT, &[])?;
    Ok(())
}

pub fn show_fade_panel(w: &mut dyn World, this: u32) -> Res<()> {
    let player = w.r32(this)?;
    fade_in(w, player)
}

pub fn hide_fade_panel(w: &mut dyn World, this: u32) -> Res<()> {
    let player = w.r32(this)?;
    fade_out(w, player)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Calls {
        log: Vec<String>,
        swapped: bool,
        window: u32,
    }

    impl Host for Calls {
        fn bink_pause(&mut self, bink: u32, pause: u32) {
            self.log.push(format!("BinkPause({bink:#x}, {pause})"));
        }
        fn set_thread_priority(&mut self, thread: u32, priority: u32) {
            self.log.push(format!("SetThreadPriority({thread:#x}, {priority})"));
        }
        fn set_event(&mut self, event: u32) {
            self.log.push(format!("SetEvent({event:#x})"));
        }
        fn def_window_proc(&mut self, _: u32, msg: u32, _: u32, _: u32) -> u32 {
            self.log.push(format!("DefWindowProcA({msg:#x})"));
            7
        }
        fn post_message(&mut self, hwnd: u32, msg: u32, _: u32, _: u32) {
            self.log.push(format!("PostMessageA({hwnd:#x}, {msg:#x})"));
        }
        fn focus_lost(&mut self) {
            self.log.push("focus lost".into());
        }
        fn focus_back(&mut self) {
            self.log.push("focus back".into());
        }
        fn buttons_swapped(&mut self) -> bool {
            self.swapped
        }
        fn game_window(&mut self) -> u32 {
            self.window
        }
        fn closing(&mut self) {
            self.log.push("closing".into());
        }
        fn place_window(&mut self, lparam: u32) {
            self.log.push(format!("place({lparam:#x})"));
        }
        fn free(&mut self, block: u32) {
            self.log.push(format!("free({block:#x})"));
        }
    }

    fn playing() -> Internal {
        Internal { state: 1, skippable: 1, bink: 0x1234, ..Internal::default() }
    }

    #[test]
    fn the_left_release_skips_unless_the_buttons_are_swapped() {
        let mut h = Calls::default();
        let mut m = playing();
        assert_eq!(window_proc(Some(&mut m), &mut h, 1, WM_RBUTTONUP, 0, 0), 0);
        assert_eq!(m.cancel, 0);
        assert_eq!(window_proc(Some(&mut m), &mut h, 1, WM_LBUTTONUP, 0, 0), 0);
        assert_eq!((m.cancel, m.cancel_list), (1, 0));
        let mut m = playing();
        h.swapped = true;
        window_proc(Some(&mut m), &mut h, 1, WM_LBUTTONUP, 0, 0);
        assert_eq!(m.cancel, 0);
        window_proc(Some(&mut m), &mut h, 1, WM_RBUTTONUP, 0, 0);
        assert_eq!(m.cancel, 1);
        assert!(h.log.is_empty());
    }

    /// CancelMovie: an unskippable movie or one not playing keeps on, unless forced; the
    /// list flag is written either way. Escape then goes on to DefWindowProcA.
    #[test]
    fn escape_cancels_only_a_skippable_playing_movie() {
        let mut h = Calls::default();
        let mut m = Internal { state: 1, skippable: 0, cancel_list: 9, ..Internal::default() };
        assert_eq!(window_proc(Some(&mut m), &mut h, 1, WM_KEYDOWN, VK_ESCAPE, 0), 7);
        assert_eq!((m.cancel, m.cancel_list), (0, 0));
        let mut m = Internal { state: 2, skippable: 1, ..Internal::default() };
        window_proc(Some(&mut m), &mut h, 1, WM_KEYDOWN, VK_ESCAPE, 0);
        assert_eq!(m.cancel, 0);
        let mut m = playing();
        window_proc(Some(&mut m), &mut h, 1, WM_KEYDOWN, VK_ESCAPE, 0);
        assert_eq!(m.cancel, 1);
        cancel_movie(&mut m, 1, 1);
        assert_eq!((m.cancel, m.cancel_list), (1, 1));
        assert_eq!(h.log, ["DefWindowProcA(0x100)", "DefWindowProcA(0x100)", "DefWindowProcA(0x100)"]);
    }

    /// Alt+F4: only with Alt held and the game's window there; the closing flag, the whole
    /// list cancelled even when unskippable, WM_CLOSE posted, then DefWindowProcA.
    #[test]
    fn alt_f4_cancels_the_list_and_closes_the_game() {
        let mut h = Calls { window: 0x55, ..Calls::default() };
        let mut m = Internal { state: 1, skippable: 0, ..Internal::default() };
        window_proc(Some(&mut m), &mut h, 1, WM_SYSKEYDOWN, VK_F4, 0);
        assert_eq!(m.cancel, 0);
        window_proc(Some(&mut m), &mut h, 1, WM_SYSKEYDOWN, VK_F4, ALT_DOWN);
        assert_eq!((m.cancel, m.cancel_list), (1, 1));
        assert_eq!(h.log, ["DefWindowProcA(0x104)", "closing", "PostMessageA(0x55, 0x10)", "DefWindowProcA(0x104)"]);
    }

    /// Alt+Enter and the focus lost: a pause of kind 0 asked and Bink paused
    /// once; Alt+Enter answers 0 itself, the focus goes on to DefWindowProcA after telling the client
    /// keeps the movie going on a focus loss; the focus back only tells the client.
    #[test]
    fn alt_enter_and_the_focus_lost_pause_the_movie() {
        let mut h = Calls::default();
        let mut m = Internal { pause_kind: 3, ..playing() };
        assert_eq!(window_proc(Some(&mut m), &mut h, 1, WM_SYSKEYUP, VK_RETURN, ALT_DOWN), 0);
        assert_eq!((m.pause, m.pause_kind, m.paused), (1, 3, 1));
        assert_eq!(window_proc(Some(&mut m), &mut h, 1, WM_ACTIVATEAPP, 0, 0), 7);
        assert_eq!(h.log, ["BinkPause(0x1234, 1)", "focus lost", "DefWindowProcA(0x1c)"]);
        let mut h = Calls::default();
        let mut m = Internal { keep_on_focus: 1, ..playing() };
        window_proc(Some(&mut m), &mut h, 1, WM_ACTIVATEAPP, 0, 0);
        window_proc(Some(&mut m), &mut h, 1, WM_ACTIVATEAPP, 1, 0);
        assert_eq!((m.pause, m.paused), (0, 0));
        assert_eq!(h.log, ["DefWindowProcA(0x1c)", "focus back", "DefWindowProcA(0x1c)"]);
        let mut m = Internal::default();
        pause_request(&mut m, 2);
        pause_request(&mut m, 0);
        assert_eq!(m.pause_kind, 2);
        pause_request(&mut m, 1);
        assert_eq!(m.pause_kind, 1);
    }

    #[test]
    fn a_paused_movie_goes_on_and_the_thread_restarts() {
        let mut h = Calls::default();
        let mut m = Internal { paused: 1, thread: 0x77, event: 0x88, ..playing() };
        resume(&mut m, &mut h);
        resume(&mut m, &mut h);
        restart_async(&mut m, &mut h);
        assert_eq!((m.paused, m.state), (0, 1));
        assert_eq!(h.log, ["BinkPause(0x1234, 0)", "SetThreadPriority(0x77, 0)", "SetThreadPriority(0x77, 0)", "SetEvent(0x88)"]);
    }
}
