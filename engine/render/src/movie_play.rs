//! The movie player's playing half, step by step with the game ( "The player's
//! thread"):
//!
//! - ****, the movie thread: `thread_enter` and `thread_pass` (one pass of its endless
//! loop: the wait, the movies of the list one by one, the end-of-list posts); `movie_thread` runs
//! the passes until the quit word ends it

use crate::movie_window::{self as mw, Internal};

pub const PLAY_MOVIES_ASYNC: u32 = 0x0040_da40;
pub const THREAD: u32 = 0x0040_d430;
pub const MOVIE_LOOP: u32 = 0x0040_d6f0;
pub const INITIALIZE_MOVIE: u32 = 0x0040_cc70;
pub const FINISH_MOVIE: u32 = 0x0040_da20;
pub const CLOSE_MOVIE: u32 = 0x0040_cb20;
pub const COPY_LIST: u32 = 0x0040_df70;
pub const ASSIGN_FLAGS: u32 = 0x0040_e120;
pub const CLEAR_FLAGS: u32 = 0x0061_69e0;
pub const SET_SIZE: u32 = 0x0040_dfe0;
pub const G_PLAYER: u32 = 0x00a1_b9e4;
pub const G_WINDOW: u32 = 0x00a1_b9e8;
pub const G_CLASS: u32 = 0x00a1_b9ec;
pub const G_STOPPED: u32 = 0x00a1_b76c;
pub const G_WAIT: u32 = 0x00a1_b748;

/// The messages the thread posts to the game's window when the list ends.
pub const WM_MOVIES_PAUSED: u32 = 0x409;
pub const WM_MOVIES_DONE: u32 = 0x40a;
pub const WM_ACTIVATEAPP: u32 = 0x1c;

/// The input events that end a movie, skippable or not (keymap.2da rows Options, MGshoot, ArrowUp, ArrowDown).
pub const CANCEL_EVENTS: [u32; 4] = [0x10, 0x11, 0x4d, 0x4e];

/// What the thread, the loop and InitializeMovie all use: Win32 and the renderer.
pub trait Shared: mw::Host {
    /// : the game's render window (the parent of the movie window, the target of the posts).
    fn render_window(&mut self) -> u32;
    /// Sleep (the thread's, the loop's and InitializeMovie's wait): `m` is the player's block, which another
    /// thread of the game changes meanwhile.
    fn sleep(&mut self, m: &mut Internal, ms: u32);
    /// The renderer's dispatch table slot +4.
    fn renderer_slot4(&mut self) -> u32;
}

// --- PlayMoviesAsync ----------------------------------------------------------------------------------

pub trait AsyncHost: mw::Host {
    /// on +8 with the source list: the count cleared, a copy of each entry added.
    fn copy_movie_list(&mut self, m: &mut Internal, from: u32);
    /// CExoArrayList<unsigned long>::operator= on with the source list.
    fn assign_flag_list(&mut self, m: &mut Internal, from: u32);
    fn clear_flag_list(&mut self, m: &mut Internal, arg: u32);
}

/// CExoMoviePlayerInternal::PlayMoviesAsync (list, skippable, flags).
pub fn play_movies_async(m: &mut Internal, host: &mut dyn AsyncHost, list: u32, skippable: u32, flags: u32) {
    host.set_thread_priority(m.thread, 0);
    host.copy_movie_list(m, list);
    m.async_arg = skippable;
    if flags != 0 {
        host.assign_flag_list(m, flags);
    } else {
        host.clear_flag_list(m, 0);
    }
    m.state = 1;
    host.set_event(m.event);
}

// --- The thread --------------------------------------------------------------------------

/// The globals the thread writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThreadGlobals {
    /// : the player the window procedure reads.
    pub player: u32,
    /// : 1 when a pause ended the list (the movies are to start again), 0 when the list ended.
    pub stopped: u32,
}

pub trait ThreadHost: Shared {
    /// WaitForSingleObject(the thread's event, INFINITE).
    fn wait_for_single_object(&mut self, m: &mut Internal, event: u32);
    /// CExoString::operator!=(the list's entry, "").
    fn entry_not_empty(&mut self, m: &Internal, index: i32) -> bool;
    /// The flag list's word.
    fn flag(&mut self, m: &Internal, index: i32) -> u32;
    /// CExoMoviePlayerInternal::InitializeMovie(the list's entry).
    fn initialize_movie(&mut self, m: &mut Internal, index: i32) -> u32;
    fn movie_loop(&mut self, m: &mut Internal, arg: u32);
    /// CExoString::operator=(the list's entry, ""): the entry played is emptied.
    fn clear_entry(&mut self, m: &mut Internal, index: i32);
    fn finish_movie(&mut self, m: &mut Internal);
    /// CExoArrayList<CExoString>::SetSize(0) on +8.
    fn clear_list(&mut self, m: &mut Internal);
}

/// The thread's start: the player's global set; none ends the thread (ExitThread(0)). True when it goes on.
pub fn thread_enter(g: &mut ThreadGlobals, player: u32) -> bool {
    g.player = player;
    player != 0
}

/// What a pass of the thread ends in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    /// ExitThread(0): the quit word was set when the wait released.
    Exit,
    /// The pass is over, the thread waits again.
    Again,
}

/// One pass of endless loop: the wait; the quit word; each movie of the list (its
/// skippable word from the flag list: 1 when the list is empty or too short; InitializeMovie, the frame
/// loop, a sleep of 5 ms, the entry emptied unless a pause was asked, a movie that may not be
/// skipped clears its cancel, one that may goes on to the next unless the whole list was cancelled); the
/// list emptied unless a pause was asked; the flags cleared; then the posts: after a pause the stop flag and
/// the pause message (0x409, 0 when the renderer's slot +4 answers 1, else 1) when the pause was of kind 1
/// else WM_ACTIVATEAPP 0; after a plain end the flag 0 and 0x40a.
pub fn thread_pass(m: &mut Internal, g: &mut ThreadGlobals, host: &mut dyn ThreadHost) -> Flow {
    host.wait_for_single_object(m, m.event);
    if m.quit != 0 {
        return Flow::Exit;
    }
    let mut i = 0i32;
    while i < m.list_count as i32 {
        host.entry_not_empty(m, i);
        i += 1;
    }
    m.skippable = 1;
    i = 0;
    while i < m.list_count as i32 {
        if host.entry_not_empty(m, i) {
            let n = m.flags_count as i32;
            if n > 0 {
                if i < m.flags_count as i32 {
                    m.skippable = host.flag(m, i);
                } else {
                    m.skippable = 1;
                }
            }
            if host.initialize_movie(m, i) == 1 {
                host.movie_loop(m, 1);
                host.sleep(m, 5);
                if m.pause == 0 {
                    host.clear_entry(m, i);
                }
                host.finish_movie(m);
            }
            if m.skippable == 0 {
                m.cancel = 0;
            } else if m.cancel == 1 {
                if m.cancel_list != 0 {
                    break;
                }
                m.cancel = 0;
            }
        }
        i += 1;
    }
    if m.pause == 0 {
        host.clear_list(m);
    }
    m.cancel = 0;
    m.cancel_list = 0;
    m.state = 0;
    if m.pause == 1 {
        g.stopped = 1;
        if m.pause_kind == 1 {
            let answer = host.renderer_slot4();
            let window = host.render_window();
            host.post_message(window, WM_MOVIES_PAUSED, if answer == 1 { 0 } else { 1 }, 0);
        } else {
            let window = host.render_window();
            host.post_message(window, WM_ACTIVATEAPP, 0, 0);
        }
        m.pause_kind = 0;
        m.pause = 0;
    } else {
        g.stopped = 0;
        let window = host.render_window();
        host.post_message(window, WM_MOVIES_DONE, 0, 0);
    }
    Flow::Again
}

/// whole: the passes until the quit word ends the thread (or at once with no player).
pub fn movie_thread(m: &mut Internal, g: &mut ThreadGlobals, host: &mut dyn ThreadHost, player: u32) {
    if !thread_enter(g, player) {
        return;
    }
    while thread_pass(m, g, host) == Flow::Again {}
}

// --- The frame loop ----------------------------------------------------------------------

/// One entry of the input events: its first word and the event code
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawEvent {
    pub first: u32,
    pub code: u32,
}

pub trait LoopHost: Shared {
    /// : the events (every entry's code is read).
    fn events(&mut self) -> Vec<RawEvent>;
    /// CExoInput::ClearEvents.
    fn clear_events(&mut self);
    /// The Bink handle's frame count (+8) and the frame it is at.
    fn bink_frames(&mut self, bink: u32) -> (u32, u32);
    fn bink_do_frame(&mut self, bink: u32);
    /// BinkBufferLock: nonzero when the buffer's surface is there.
    fn buffer_lock(&mut self, buffer: u32) -> u32;
    fn buffer_word(&mut self, buffer: u32, offset: u32) -> u32;
    /// BinkCopyToBuffer(bink, pixels, pitch, height, x, y, surface type).
    #[allow(clippy::too_many_arguments)]
    fn bink_copy_to_buffer(&mut self, bink: u32, pixels: u32, pitch: u32, height: u32, x: u32, y: u32, surface: u32);
    fn buffer_unlock(&mut self, buffer: u32);
    /// BinkGetRects(bink, surface type): the number of changed rectangles.
    fn bink_get_rects(&mut self, bink: u32, surface: u32) -> u32;
    /// BinkBufferBlit(buffer, the rectangles, their number).
    fn buffer_blit(&mut self, buffer: u32, rects: u32, count: u32);
    fn bink_next_frame(&mut self, bink: u32);
    /// BinkWait: 1 while the next frame is not due.
    fn bink_wait(&mut self, bink: u32) -> u32;
    /// The events' list freed (the stack list's Free).
    fn free_events(&mut self);
    /// PeekMessageA(&msg, 0, 0, 0, 0) and GetMessageA(&msg, 0, 0, 0): a message waits, one was taken.
    fn peek_message(&mut self) -> bool;
    fn get_message(&mut self) -> bool;
    fn translate_message(&mut self);
    /// DispatchMessageA: the movie window's procedure may change the player's fields.
    fn dispatch_message(&mut self, m: &mut Internal);
    /// BinkGetSummary(bink, &summary).
    fn bink_get_summary(&mut self, bink: u32);
}

/// The first half of one frame of loop, up to BinkNextFrame: the input events (one of the
/// cancel events with a non-zero first word sets the cancel and clears the input's events), BinkDoFrame, the
/// buffer locked and copied to and unlocked when it locks, the changed rectangles blitted, the next frame.
pub fn frame_pass(m: &mut Internal, host: &mut dyn LoopHost) {
    for e in host.events() {
        if e.first != 0 && CANCEL_EVENTS.contains(&e.code) {
            m.cancel = 1;
            host.clear_events();
        }
    }
    host.bink_do_frame(m.bink);
    if host.buffer_lock(m.buffer) != 0 {
        let pixels = host.buffer_word(m.buffer, 0x14);
        let pitch = host.buffer_word(m.buffer, 0x18);
        let height = host.buffer_word(m.buffer, 4);
        let surface = host.buffer_word(m.buffer, 0x10);
        host.bink_copy_to_buffer(m.bink, pixels, pitch, height, 0, 0, surface);
        host.buffer_unlock(m.buffer);
    }
    let surface = host.buffer_word(m.buffer, 0x10);
    let rects = host.bink_get_rects(m.bink, surface);
    host.buffer_blit(m.buffer, m.bink.wrapping_add(0x34), rects);
    host.bink_next_frame(m.bink);
}

/// The wait after BinkNextFrame: BinkWait, a Sleep(1) while it answers 1, until the pause word is set.
pub fn wait_pass(m: &mut Internal, host: &mut dyn LoopHost) {
    loop {
        if host.bink_wait(m.bink) != 1 {
            break;
        }
        host.sleep(m, 1);
        if m.paused != 0 {
            break;
        }
    }
}

/// The end of one frame: the cancel or the pause ends the loop (the events freed first); otherwise the
/// window's messages are pumped (peeked, taken, translated and dispatched until none is left or the queue
/// quits) and the events freed. True when the loop goes on.
pub fn end_pass(m: &mut Internal, host: &mut dyn LoopHost) -> bool {
    if m.cancel == 1 || m.paused != 0 {
        host.free_events();
        return false;
    }
    while host.peek_message() && host.get_message() {
        host.translate_message();
        host.dispatch_message(m);
    }
    host.free_events();
    true
}

/// (the argument, 1, is not read): with a Bink handle, the paused movie goes on
/// then frames run while the handle's frame counter is not at its frame count; BinkGetSummary closes the
/// movie's run. Answers 0.
pub fn movie_loop(m: &mut Internal, host: &mut dyn LoopHost) -> u32 {
    if m.bink == 0 {
        return 0;
    }
    if m.paused != 0 {
        mw::resume(m, host);
    }
    loop {
        let (frames, at) = host.bink_frames(m.bink);
        if frames == at {
            break;
        }
        frame_pass(m, host);
        wait_pass(m, host);
        if !end_pass(m, host) {
            break;
        }
    }
    host.bink_get_summary(m.bink);
    0
}

// --- InitializeMovie --------------------------------------------------------------------------

/// The globals InitializeMovie writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Globals {
    /// : the movie window.
    pub window: u32,
    /// : 1 once the window class is registered.
    pub class_made: u32,
}

/// The WNDCLASSA RegisterClassA is given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WndClass {
    pub style: u32,
    pub procedure: u32,
    pub class_extra: u32,
    pub window_extra: u32,
    pub instance: u32,
    pub icon: u32,
    pub cursor: u32,
    pub background: u32,
    pub menu_name: u32,
    pub class_name: u32,
}

/// The window procedure's address, the class and window names, the resource ids
/// and styles InitializeMovie passes.
pub const WINDOW_PROC: u32 = 0x0040_c4a0;
pub const CLASS_NAME: u32 = 0x0098_6d88;
pub const WINDOW_TITLE: u32 = 0x0098_6d70;
pub const ERROR_TITLE: u32 = 0x0098_6c58;
pub const ICON_ID: u32 = 0x65;
pub const CURSOR_ID: u32 = 0x7f00;
pub const WINDOW_STYLE: u32 = 0x9000_0000;
pub const WINDOW_LONG_STYLE: u32 = 0x8200_0000;
pub const GWL_STYLE: i32 = -16;
pub const HWND_TOPMOST: u32 = 0xffff_ffff;
pub const SWP_FLAGS: u32 = 0x121;
pub const BINK_OPEN_FLAGS: u32 = 0x0800_0000;
pub const BINK_BUFFER_FLAGS: u32 = 0x5d00_0000;
pub const PATBLT_BLACKNESS: u32 = 0x42;
pub const SW_SHOWNA: u32 = 8;
pub const FILE_TYPE_MOVIE: u32 = 0x80f;
/// "CExoMoviePlayerInternal::CExoMoviePlayerInternal Can't open movie: ", then the name.
pub const FAILURE_PREFIX: &[u8] = b"CExoMoviePlayerInternal::CExoMoviePlayerInternal()  Can't open movie: ";

pub trait InitHost: Shared {
    /// : the game's module handle.
    fn instance(&mut self) -> u32;
    fn load_icon(&mut self, instance: u32, id: u32) -> u32;
    fn load_cursor(&mut self, instance: u32, id: u32) -> u32;
    /// RegisterClassA: the atom (0 on failure).
    fn register_class(&mut self, class: &WndClass) -> u32;
    /// GetLastError, FormatMessageA(0x1300, 0, error, 0x400, &buffer, 0, 0): the message's buffer.
    fn get_last_error(&mut self) -> u32;
    fn format_message(&mut self, error: u32) -> u32;
    /// MessageBoxA(0, text, "Error", 0x40) and LocalFree(text).
    fn message_box(&mut self, text: u32);
    fn local_free(&mut self, text: u32);
    /// GetWindowInfo's client rectangle (left, top, right, bottom), or none when it fails.
    fn get_window_info(&mut self, window: u32) -> Option<[i32; 4]>;
    /// CreateWindowExA.
    fn create_window(&mut self, x: i32, y: i32, width: i32, height: i32, parent: u32, instance: u32) -> u32;
    fn set_capture(&mut self, window: u32);
    fn set_window_long(&mut self, window: u32, index: i32, value: u32);
    #[allow(clippy::too_many_arguments)]
    fn set_window_pos(&mut self, window: u32, after: u32, x: i32, y: i32, width: i32, height: i32, flags: u32);
    /// The text of a CExoString (CStr), a CExoString at an address.
    fn cstr(&mut self, string: u32) -> Vec<u8>;
    /// CExoString::operator=(a CExoString): `to` takes a copy of `from`.
    fn assign_string(&mut self, to: u32, from: u32);
    /// (CStr(string)) then CExoString::operator=(char const*) on the same string: the name with the
    /// movies' folder prefix.
    fn assign_prefixed(&mut self, string: u32);
    /// CExoAliasList::ResolveFileName(a temporary, the name, the type): the temporary.
    fn resolve_file_name(&mut self, name: u32, kind: u32) -> u32;
    /// The temporary's destructor.
    fn release_string(&mut self, string: u32);
    /// AIL_quick_handles(&handles, 0, 0).
    fn ail_quick_handles(&mut self);
    /// BinkSetSoundSystem(BinkOpenDirectSound, 0).
    fn bink_set_sound_system(&mut self);
    /// BinkOpen(CStr, flags): the handle (0: failed).
    fn bink_open(&mut self, name: u32, flags: u32) -> u32;
    /// The error's text built from the name (a CExoString local, operator=, operator+, discarded).
    fn failure_message(&mut self, name: u32);
    fn close_movie(&mut self, m: &mut Internal, g: &mut Globals);
    fn bink_buffer_open(&mut self, window: u32, width: u32, height: u32, flags: u32) -> u32;
    fn bink_close(&mut self, bink: u32);
    /// The Bink handle's width (+0) and height (+4).
    fn bink_size(&mut self, bink: u32) -> (u32, u32);
    fn movie_volume_setting(&mut self) -> u32;
    fn volume_muted(&mut self) -> u32;
    fn bink_set_volume(&mut self, bink: u32, track: u32, volume: u32);
    fn bink_buffer_set_scale(&mut self, buffer: u32, width: u32, height: u32);
    fn bink_buffer_set_offset(&mut self, buffer: u32, x: u32, y: u32);
    /// read each time round the wait.
    fn load_flag(&mut self) -> u32;
    /// GetDC(window), PatBlt(dc, 0, 0, the screen's width, height, 0x42), ReleaseDC(window, dc).
    fn get_dc(&mut self, window: u32) -> u32;
    fn screen_size(&mut self) -> (u32, u32);
    fn pat_blt(&mut self, dc: u32, width: u32, height: u32, rop: u32);
    fn release_dc(&mut self, window: u32, dc: u32);
    fn show_window(&mut self, window: u32, command: u32);
}

/// The movie volume word: BinkSetVolume's third argument, (the setting << 15) / 100, the setting 0 when the
/// app's mute flag is set.
pub fn volume_word(setting: u32, muted: u32) -> u32 {
    let v = if muted != 0 { 0 } else { setting & 0xff };
    (v << 15) / 100
}

/// How the movie sits in the window, as InitializeMovie computes it (the window's rectangle's width and height
/// the movie's): `scale` is what BinkBufferSetScale is given when the widths differ (the ratio is stored as an
/// f32; the products are rounded as the x87 does and truncated by ), `x` and `y` BinkBufferSetOffset's
/// arguments (with equal widths an unsigned halving, wrong for a taller movie; else a signed halving toward 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub scale: Option<(i32, i32)>,
    pub x: u32,
    pub y: u32,
}

pub fn placement(width: i32, height: i32, movie: (u32, u32)) -> Placement {
    if width as u32 == movie.0 {
        Placement { scale: None, x: (width.wrapping_sub(movie.0 as i32) as u32) >> 1, y: (height.wrapping_sub(movie.1 as i32) as u32) >> 1 }
    } else {
        let ratio = (width as f64 / movie.0 as f64) as f32;
        let w = (movie.0 as f64 * ratio as f64) as i32;
        let h = (movie.1 as f64 * ratio as f64) as i32;
        let half = |v: i32| (v - (v >> 31)) >> 1;
        Placement { scale: Some((w, h)), x: half(width.wrapping_sub(w)) as u32, y: half(height.wrapping_sub(h)) as u32 }
    }
}

/// CExoMoviePlayerInternal::InitializeMovie (`this` the player's block, `name` the CExoString it is given):
/// 1 when the movie is open and its window shown, 0 when the class could not be made, the window's
/// information is missing, Bink or its buffer would not open.
pub fn initialize_movie(this: u32, m: &mut Internal, g: &mut Globals, host: &mut dyn InitHost, name: u32) -> u32 {
    let own_name = this.wrapping_add(mw::off::NAME);
    m.window = 0;
    g.window = 0;
    if g.class_made == 0 {
        let instance = host.instance();
        let icon = host.load_icon(instance, ICON_ID);
        let cursor = host.load_cursor(0, CURSOR_ID);
        let class = WndClass { style: 0, procedure: WINDOW_PROC, class_extra: 0, window_extra: 0, instance, icon, cursor, background: 0, menu_name: 0, class_name: CLASS_NAME };
        if host.register_class(&class) & 0xffff == 0 {
            let error = host.get_last_error();
            let text = host.format_message(error);
            host.message_box(text);
            host.local_free(text);
            return 0;
        }
        g.class_made = 1;
    }
    m.state = 1;
    let parent = host.render_window();
    let Some([left, top, right, bottom]) = host.get_window_info(parent) else { return 0 };
    let instance = host.instance();
    m.window = host.create_window(left, top, right.wrapping_sub(left), bottom.wrapping_sub(top), parent, instance);
    g.window = m.window;
    host.set_capture(g.window);
    host.renderer_slot4();
    host.set_window_long(m.window, GWL_STYLE, WINDOW_LONG_STYLE);
    host.set_window_pos(m.window, HWND_TOPMOST, left, top, right.wrapping_sub(left), bottom.wrapping_sub(top), SWP_FLAGS);
    m.word_60 = 0;
    if m.paused == 0 {
        m.bink = 0;
    }
    let text = host.cstr(name);
    if !text.contains(&b'.') {
        host.assign_string(own_name, name);
        let own = host.cstr(own_name);
        if !own.contains(&b':') {
            host.assign_prefixed(own_name);
        }
        let resolved = host.resolve_file_name(own_name, FILE_TYPE_MOVIE);
        host.assign_string(own_name, resolved);
        host.release_string(resolved);
    } else {
        host.assign_string(own_name, name);
    }
    host.ail_quick_handles();
    host.bink_set_sound_system();
    if m.paused == 0 {
        m.bink = host.bink_open(own_name, BINK_OPEN_FLAGS);
    }
    if m.bink == 0 {
        host.failure_message(own_name);
        host.close_movie(m, g);
        m.state = 0;
        return 0;
    }
    m.buffer = 0;
    let (movie_w, movie_h) = host.bink_size(m.bink);
    m.buffer = host.bink_buffer_open(m.window, movie_w, movie_h, BINK_BUFFER_FLAGS);
    if m.buffer == 0 {
        host.bink_close(m.bink);
        m.state = 0;
        return 0;
    }
    let setting = host.movie_volume_setting();
    let muted = host.volume_muted();
    host.bink_set_volume(m.bink, 0, volume_word(setting, muted));
    let (width, height) = (right.wrapping_sub(left), bottom.wrapping_sub(top));
    let (movie_w, movie_h) = host.bink_size(m.bink);
    let place = placement(width, height, (movie_w, movie_h));
    if let Some((w, h)) = place.scale {
        host.bink_buffer_set_scale(m.buffer, w as u32, h as u32);
    }
    m.x = place.x;
    m.y = place.y;
    host.bink_buffer_set_offset(m.buffer, m.x, m.y);
    m.state = 1;
    while host.load_flag() == 1 {
        host.sleep(m, 1);
    }
    let dc = host.get_dc(parent);
    let (sw, sh) = host.screen_size();
    host.pat_blt(dc, sw, sh, PATBLT_BLACKNESS);
    host.release_dc(parent, dc);
    host.show_window(m.window, SW_SHOWNA);
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_volume_word_is_the_fixed_point_fraction_and_the_mute_flag_zeroes_it() {
        assert_eq!(volume_word(100, 0), 32768);
        assert_eq!(volume_word(85, 0), 27852);
        assert_eq!(volume_word(85, 1), 0);
        assert_eq!(volume_word(0, 0), 0);
        // The setting is a byte.
        assert_eq!(volume_word(255, 0), (255 << 15) / 100);
    }

    /// The placement: 1600x680 in 1280x720 is scaled by 0.8 and centred with a signed halving; the same width
    /// is the unsigned halving (a taller movie wraps); 1920 wide in 1366 truncates to 1365.
    #[test]
    fn the_placement_scales_to_the_width_and_halves() {
        assert_eq!(placement(1280, 720, (1600, 680)), Placement { scale: Some((1280, 544)), x: 0, y: 88 });
        assert_eq!(placement(1600, 900, (1600, 680)), Placement { scale: None, x: 0, y: 110 });
        assert_eq!(placement(1600, 600, (1600, 680)), Placement { scale: None, x: 0, y: (-80i32 as u32) >> 1 });
        assert_eq!(placement(1366, 768, (1920, 1080)), Placement { scale: Some((1365, 768)), x: 0, y: 0 });
        // A 4:3 movie in a 16:9 window: scaled by 2, its top and bottom cut (the offset negative: halved toward 0).
        assert_eq!(placement(1280, 720, (640, 480)), Placement { scale: Some((1280, 960)), x: 0, y: (-120i32) as u32 });
        assert_eq!(placement(1281, 720, (640, 480)).scale, Some((1281, 960)));
    }

    #[test]
    fn the_cancel_events_are_the_four_the_loop_names() {
        assert_eq!(CANCEL_EVENTS, [0x10, 0x11, 0x4d, 0x4e]);
        assert!(FAILURE_PREFIX.ends_with(b"movie: "));
    }
}
