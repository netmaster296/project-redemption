//! Playing a list of movies: `Player` opens them one after the other as
//! `Stream`s, feeds their audio to a streamed mixer voice a second ahead and keeps the video on
//! the audio's clock as Bink does; Esc or the left button's release ends the movie showing (if
//! it may be skipped), the focus lost stops it and the focus back restarts it
//! . `Screen` draws the frame on any wgpu target
//! `play_window` and `play_headless` drive a `Player` for the viewer's start-up sequence and
//! tests.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use tsl_audio::mixer::Mixer;
use tsl_audio::system::VoiceId;
use tsl_movies::Stream;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::movie::{FORMAT_OFFSCREEN, Gfx};

pub use tsl_render::overlay::{CANCEL_EVENTS, cancel_event_of};
use tsl_render::movie_play::{self as mp, RawEvent};
use tsl_render::movie_window::{self, Internal, window_proc};

/// A movie of a list and whether the player may skip it (QueueMovie's flag; 1 past the flags).
#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub skippable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Audio {
    None,
    /// The default output device at this gain.
    Device(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum End {
    Finished,
    /// Skipped, and by what.
    Skipped(&'static str),
    Missing,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Played {
    pub name: String,
    pub end: End,
    /// Seconds of the movie shown.
    pub at: f64,
    pub drawn: u64,
    pub late: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub movies: Vec<Played>,
}

impl Report {
    pub fn finished(&self) -> usize {
        self.movies.iter().filter(|m| m.end == End::Finished).count()
    }

    pub fn skipped(&self) -> usize {
        self.movies.iter().filter(|m| matches!(m.end, End::Skipped(_))).count()
    }

    pub fn print(&self) {
        println!("movies: {} played to the end, {} skipped, {} missing or failed", self.finished(), self.skipped(), self.movies.len() - self.finished() - self.skipped());
    }
}

/// What the movie window's rules call, over the player (movie_window.rs `Host`): Bink's pause stops
/// the movie, the client's focus back restarts it, WM_CLOSE closes the window; the rest (the thread,
/// DefWindowProcA, the window's placement) has nothing to do here.
struct WindowHost<'a> {
    player: &'a mut Player,
    close: bool,
}

impl movie_window::Host for WindowHost<'_> {
    fn bink_pause(&mut self, _bink: u32, pause: u32) {
        if pause != 0 {
            self.player.pause();
        }
    }
    fn set_thread_priority(&mut self, _thread: u32, _priority: u32) {}
    fn set_event(&mut self, _event: u32) {}
    fn def_window_proc(&mut self, _hwnd: u32, _msg: u32, _wparam: u32, _lparam: u32) -> u32 {
        0
    }
    fn post_message(&mut self, _hwnd: u32, msg: u32, _wparam: u32, _lparam: u32) {
        if msg == movie_window::WM_CLOSE {
            self.close = true;
        }
    }
    fn focus_lost(&mut self) {}
    fn focus_back(&mut self) {
        self.player.resume();
    }
    /// CClientOptions (the viewer's movies run with the options' defaults: not swapped).
    fn buttons_swapped(&mut self) -> bool {
        false
    }
    fn game_window(&mut self) -> u32 {
        1
    }
    fn closing(&mut self) {
        println!("movies: closing (Alt+F4: the list cancelled, WM_CLOSE posted)");
    }
    fn place_window(&mut self, _lparam: u32) {}
    fn free(&mut self, _block: u32) {}
}

/// What the time of the next step is.
#[derive(Clone, Copy)]
pub enum Clock {
    /// The audio's position, else the wall clock.
    Wall(Instant),
    /// This many seconds on from the last step (a headless run).
    Virtual(f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// `fresh`: a new frame to upload; `changed`: another movie began (its size may differ).
    Playing { fresh: bool, changed: bool },
    Done,
}

struct AudioOut {
    mixer: Arc<Mutex<Mixer>>,
    _output: tsl_audio::output::Output,
    gain: f32,
}

struct Current {
    name: String,
    stream: Stream,
    skippable: bool,
    rgba: Vec<u8>,
    voice: Option<VoiceId>,
    audio_ended: bool,
    opened: Instant,
    wall_start: Option<Instant>,
    /// Anchored seconds when transitioning from audio clock to wall clock so end-of-audio never jumps.
    wall_base: f64,
    use_wall: bool,
    /// The virtual clock's seconds.
    vt: f64,
    /// The seconds last shown.
    at: f64,
    drawn: u64,
    late: u64,
    paused: bool,
    serial: u64,
}

pub struct Player {
    game: PathBuf,
    items: Vec<Item>,
    /// The next item to open.
    next: usize,
    looping: bool,
    mode: Audio,
    out: Option<AudioOut>,
    out_tried: bool,
    cur: Option<Current>,
    report: Report,
    serial: u64,
    /// The input events pressed since the last frame.
    events: Vec<u32>,
}

impl Player {
    pub fn new(game: &Path, items: Vec<Item>, audio: Audio, looping: bool) -> Player {
        Player { game: game.to_path_buf(), items, next: 0, looping, mode: audio, out: None, out_tried: false, cur: None, report: Report::default(), serial: 0, events: Vec::new() }
    }

    /// The movie showing: its name and size.
    pub fn current(&self) -> Option<(&str, (u32, u32))> {
        self.cur.as_ref().map(|c| (c.name.as_str(), (c.stream.header.width, c.stream.header.height)))
    }

    /// Seconds of the movie shown last.
    pub fn at(&self) -> f64 {
        self.cur.as_ref().map_or(0.0, |c| c.at)
    }

    pub fn rgba(&self) -> &[u8] {
        self.cur.as_ref().map_or(&[], |c| &c.rgba)
    }

    /// Changes whenever the frame does (for the presenter's upload).
    pub fn serial(&self) -> u64 {
        self.cur.as_ref().map_or(0, |c| c.serial)
    }

    pub fn report(&self) -> &Report {
        &self.report
    }

    pub fn into_report(mut self) -> Report {
        if self.cur.is_some() {
            self.finish(End::Skipped("stopped"));
        }
        self.report
    }

    fn audio_out(&mut self) -> Option<&AudioOut> {
        if let (false, Audio::Device(gain)) = (self.out_tried, self.mode) {
            self.out_tried = true;
            let mixer = Arc::new(Mutex::new(Mixer::new(48000)));
            match tsl_audio::output::open(mixer.clone()) {
                Ok(output) => {
                    println!("movies: audio on {} at {} Hz, gain {gain:.3}", output.device, output.rate);
                    self.out = Some(AudioOut { mixer, _output: output, gain });
                }
                Err(e) => eprintln!("movies: audio: {e} (playing without sound)"),
            }
        }
        self.out.as_ref()
    }

    /// The audio voice for `c` from its first frame: a second decoded ahead.
    fn start_audio(&mut self, c: &mut Current) {
        c.audio_ended = false;
        c.voice = None;
        if c.stream.header.audio.is_empty() || self.audio_out().is_none() {
            return;
        }
        let Ok(dec) = c.stream.open_audio(0) else { return };
        let (rate, channels) = (dec.sample_rate, dec.channels as u16);
        let Some(out) = self.out.as_ref() else { return };
        let id = out.mixer.lock().unwrap_or_else(|e| e.into_inner()).start_stream(rate, channels, (out.gain, out.gain));
        c.voice = Some(id);
        let ahead = c.stream.header.fps().ceil() as usize;
        Player::feed(out, c, ahead);
    }

    /// Decodes the audio of the frames up to `until` and feeds the voice.
    fn feed(out: &AudioOut, c: &mut Current, until: usize) {
        let Some(id) = c.voice else { return };
        if c.audio_ended {
            return;
        }
        let mut pcm = Vec::new();
        let _ = c.stream.decode_audio_until(until, &mut pcm);
        let mut m = out.mixer.lock().unwrap_or_else(|e| e.into_inner());
        if !pcm.is_empty() {
            m.feed(id, &tsl_movies::audio::to_i16(&pcm));
        }
        if c.stream.audio_position() >= c.stream.header.frames as usize {
            m.end_stream(id);
            c.audio_ended = true;
        }
    }

    fn open_next(&mut self) -> bool {
        // One pass over the list at most opens nothing when every movie is missing.
        let mut opened_any = false;
        let mut wrapped = false;
        loop {
            if self.next >= self.items.len() {
                if !self.looping || self.items.is_empty() || (wrapped && !opened_any) {
                    return false;
                }
                self.next = 0;
                wrapped = true;
            }
            let item = self.items[self.next].clone();
            self.next += 1;
            let t0 = Instant::now();
            let Some(path) = tsl_movies::find(&self.game, &item.name) else {
                println!("movies: {} is not in the Movies folder", item.name);
                self.report.movies.push(Played { name: item.name, end: End::Missing, at: 0.0, drawn: 0, late: 0 });
                continue;
            };
            let stream = match Stream::open(&path) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("movies: {} failed to open: {e}", item.name);
                    self.report.movies.push(Played { name: item.name, end: End::Failed(e), at: 0.0, drawn: 0, late: 0 });
                    continue;
                }
            };
            let h = stream.header.clone();
            let mut c = Current {
                name: item.name.clone(),
                stream,
                skippable: item.skippable,
                rgba: Vec::new(),
                voice: None,
                audio_ended: false,
                opened: Instant::now(),
                wall_start: None,
                wall_base: 0.0,
                use_wall: false,
                vt: 0.0,
                at: 0.0,
                drawn: 0,
                late: 0,
                paused: false,
                serial: 0,
            };
            self.start_audio(&mut c);
            println!(
                "movies: start {} ({}x{}, {} frames, {:.1} s{}, {}; ready in {:.1} ms)",
                item.name,
                h.width,
                h.height,
                h.frames,
                h.duration(),
                h.audio.first().map(|t| format!(", audio {} Hz x {}", t.sample_rate, t.channels())).unwrap_or_default(),
                if item.skippable { "skippable" } else { "not skippable" },
                t0.elapsed().as_secs_f64() * 1000.0
            );
            opened_any = true;
            self.cur = Some(c);
            return true;
        }
    }

    fn finish(&mut self, end: End) {
        let Some(c) = self.cur.take() else { return };
        self.events.clear();
        if let (Some(id), Some(out)) = (c.voice, self.out.as_ref()) {
            out.mixer.lock().unwrap_or_else(|e| e.into_inner()).stop(id);
        }
        let errors = c.stream.video.stats.errors;
        match &end {
            End::Finished => println!("movies: end {} after {:.2} s ({} frames drawn, {} decoded late, {errors} decode errors)", c.name, c.at, c.drawn, c.late),
            End::Skipped(why) => println!("movies: skip {} at {:.2} s of {:.1} s ({why}; {} frames drawn)", c.name, c.at, c.stream.header.duration(), c.drawn),
            _ => {}
        }
        self.report.movies.push(Played { name: c.name, end, at: c.at, drawn: c.drawn, late: c.late });
    }

    /// The skip keys (Esc, the left button's release): the movie showing ends if it may be
    /// skipped (CancelMovie sets the flag only when the thread's skippable word is set); the
    /// next of the list follows. True when it ended.
    pub fn cancel(&mut self, why: &'static str) -> bool {
        match &self.cur {
            Some(c) if c.skippable => {
                self.finish(End::Skipped(why));
                true
            }
            Some(c) => {
                println!("movies: {} is not skippable; {why} ignored", c.name);
                false
            }
            None => false,
        }
    }

    /// The fields of CExoMoviePlayerInternal the movie window's rules read (movie_window.rs): a
    /// movie playing, whether it may be skipped and is paused.
    fn internal(&self) -> Internal {
        match &self.cur {
            Some(c) => Internal { state: 1, bink: 1, skippable: c.skippable as u32, paused: c.paused as u32, ..Internal::default() },
            None => Internal::default(),
        }
    }

    /// A message of the movie window through rules (`movie_window::window_proc`):
    /// what CancelMovie set ends the movie (the whole list with Alt+F4's), Bink's pause stops it
    /// and the focus back plays it again (RestartMoviesIfNecessary through the client). True when
    /// the window is to close (WM_CLOSE posted).
    pub fn window_message(&mut self, msg: u32, wparam: u32, lparam: u32, why: &'static str) -> bool {
        let mut m = self.internal();
        let before = m;
        let close = {
            let mut h = WindowHost { player: self, close: false };
            window_proc(Some(&mut m), &mut h, 0, msg, wparam, lparam);
            h.close
        };
        if m.cancel == 1 && before.cancel == 0 {
            if m.cancel_list == 1 {
                self.cancel_all(why);
            } else if self.cur.is_some() {
                self.finish(End::Skipped(why));
            }
        } else if let Some(c) = &self.cur
            && matches!(msg, movie_window::WM_KEYDOWN | movie_window::WM_LBUTTONUP | movie_window::WM_RBUTTONUP)
            && (msg != movie_window::WM_KEYDOWN || wparam == movie_window::VK_ESCAPE)
        {
            println!("movies: {} is not skippable; {why} ignored", c.name);
        }
        close
    }

    /// A pressed input event: kept for the frame loop's next frame (`movie_play::frame_pass` reads the events each
    /// frame): one of `CANCEL_EVENTS` then ends the movie showing whether or not it may be skipped
    /// and the next of the list follows. True when it is one of them and a movie shows.
    pub fn input_event(&mut self, event: u32) -> bool {
        if !CANCEL_EVENTS.contains(&event) || self.cur.is_none() {
            return false;
        }
        self.events.push(event);
        true
    }

    /// Alt+F4 / the window closing (CancelMovie(1, 1)): every movie of the list ends.
    pub fn cancel_all(&mut self, why: &'static str) {
        if self.cur.is_some() {
            self.finish(End::Skipped(why));
        }
        self.next = self.items.len();
        self.looping = false;
    }

    /// The app lost the focus (WM_ACTIVATEAPP 0): the movie stops where it is and the sound
    /// with it; the list keeps its place for `resume`.
    pub fn pause(&mut self) {
        let Some(c) = self.cur.as_mut() else { return };
        if c.paused {
            return;
        }
        c.paused = true;
        if let (Some(id), Some(out)) = (c.voice.take(), self.out.as_ref()) {
            out.mixer.lock().unwrap_or_else(|e| e.into_inner()).stop(id);
        }
        println!("movies: {} stopped (focus lost) at {:.2} s", c.name, c.at);
    }

    /// RestartMoviesIfNecessary: the interrupted movie plays again from its first
    /// frame, then the rest of the list.
    pub fn resume(&mut self) {
        let Some(mut c) = self.cur.take() else { return };
        if !c.paused {
            self.cur = Some(c);
            return;
        }
        c.stream.rewind();
        c.paused = false;
        c.wall_start = None;
        c.wall_base = 0.0;
        c.use_wall = false;
        c.vt = 0.0;
        c.at = 0.0;
        c.opened = Instant::now();
        self.start_audio(&mut c);
        println!("movies: {} restarted from the start (focus back)", c.name);
        self.cur = Some(c);
    }

    pub fn step(&mut self, clock: Clock) -> Step {
        let mut changed = false;
        loop {
            if self.cur.is_none() {
                if !self.open_next() {
                    return Step::Done;
                }
                changed = true;
            }
            let Some(mut c) = self.cur.take() else { continue };
            if c.paused {
                self.cur = Some(c);
                return Step::Playing { fresh: false, changed };
            }
            let fps = c.stream.header.fps();
            let frames = c.stream.header.frames as usize;
            let t = match clock {
                Clock::Virtual(dt) => {
                    let t = c.vt;
                    c.vt += dt;
                    t
                }
                Clock::Wall(now) => {
                    let audio = c.voice.and_then(|id| {
                        let out = self.out.as_ref()?;
                        let pos = out.mixer.lock().unwrap_or_else(|e| e.into_inner()).position(id)?;
                        Some(pos / c.stream.audio()?.sample_rate as f64)
                    });
                    match audio {
                        // The device never took the sound: anchor wall clock at `c.at` after a second.
                        Some(p) if !c.use_wall && p == 0.0 && now.duration_since(c.opened).as_secs_f64() > 1.0 => {
                            c.use_wall = true;
                            c.wall_base = c.at;
                            c.wall_start = Some(now);
                            c.wall_base
                        }
                        Some(p) if !c.use_wall => {
                            // Keep wall fallback anchored to the latest audio position so if audio
                            // drains slightly before the final video frames, video glides seamlessly.
                            c.wall_base = p;
                            c.wall_start = Some(now);
                            p
                        }
                        _ => {
                            let elapsed = now.duration_since(*c.wall_start.get_or_insert(now)).as_secs_f64();
                            c.wall_base + elapsed
                        }
                    }
                }
            };
            let target = (t * fps) as usize;
            if target >= frames {
                self.cur = Some(c);
                self.finish(End::Finished);
                continue;
            }
            // Refill the audio ring buffer before video catch-up decoding so heavy 1080p frames
            // cannot starve audio playback.
            if let Some(out) = self.out.as_ref() {
                Player::feed(out, &mut c, target + fps.ceil() as usize + 1);
            }
            // The frames due run through the game's frame loop: the input events
            // BinkDoFrame, the copy to the buffer and the blit, BinkNextFrame, then the cancel check and the
            // message pump. BinkWait and its Sleep are the window loop's own wait here: a frame is run when
            // the clock says it is due.
            let mut m = Internal { state: 1, bink: 1, buffer: 1, skippable: c.skippable as u32, paused: c.paused as u32, ..Internal::default() };
            let mut cancelled = None;
            let mut fresh = false;
            {
                let mut host = FrameHost { c: &mut c, events: &mut self.events, decoded: 0, pressed: None };
                // (A pressed event does not wait for its frame: the pass that reads it ends the movie.)
                while host.c.stream.position() <= target || !host.events.is_empty() {
                    mp::frame_pass(&mut m, &mut host);
                    fresh |= host.decoded > 0;
                    if !mp::end_pass(&mut m, &mut host) {
                        cancelled = Some(host.pressed);
                        break;
                    }
                }
            }
            if cancelled.is_some() {
                let event = cancelled.flatten();
                self.cur = Some(c);
                self.finish(End::Skipped("input event"));
                if let Some(e) = event {
                    println!("movies: input event {e:#x} cancels the movie (even one that can't be skipped)");
                }
                continue;
            }
            if fresh {
                c.stream.rgba(&mut c.rgba);
                c.drawn += 1;
                self.serial += 1;
                c.serial = self.serial;
                c.at = t;
            }
            if let Some(out) = self.out.as_ref() {
                Player::feed(out, &mut c, target + fps.ceil() as usize + 1);
            }
            self.cur = Some(c);
            return Step::Playing { fresh, changed };
        }
    }
}

/// What the game's frame loop (movie_play.rs `LoopHost`) calls, over the movie playing: BinkDoFrame decodes the
/// next frame of the stream, the buffer copy is the RGBA conversion the step does once the frames due are
/// decoded, BinkNextFrame the stream's position (already advanced), the input events the ones pressed since
/// the last frame. No window messages wait here (the viewer's own loop pumps them).
struct FrameHost<'a> {
    c: &'a mut Current,
    events: &'a mut Vec<u32>,
    /// The frames decoded by this step (the second and later are late).
    decoded: u32,
    /// The cancel event that ended the movie.
    pressed: Option<u32>,
}

impl movie_window::Host for FrameHost<'_> {
    fn bink_pause(&mut self, _bink: u32, _pause: u32) {}
    fn set_thread_priority(&mut self, _thread: u32, _priority: u32) {}
    fn set_event(&mut self, _event: u32) {}
    fn def_window_proc(&mut self, _hwnd: u32, _msg: u32, _wparam: u32, _lparam: u32) -> u32 {
        0
    }
    fn post_message(&mut self, _hwnd: u32, _msg: u32, _wparam: u32, _lparam: u32) {}
    fn focus_lost(&mut self) {}
    fn focus_back(&mut self) {}
    fn buttons_swapped(&mut self) -> bool {
        false
    }
    fn game_window(&mut self) -> u32 {
        1
    }
    fn closing(&mut self) {}
    fn place_window(&mut self, _lparam: u32) {}
    fn free(&mut self, _block: u32) {}
}

impl mp::Shared for FrameHost<'_> {
    fn render_window(&mut self) -> u32 {
        1
    }
    fn sleep(&mut self, _m: &mut Internal, _ms: u32) {}
    fn renderer_slot4(&mut self) -> u32 {
        0
    }
}

impl mp::LoopHost for FrameHost<'_> {
    fn events(&mut self) -> Vec<RawEvent> {
        let taken: Vec<RawEvent> = self.events.drain(..).map(|code| RawEvent { first: 1, code }).collect();
        self.pressed = taken.iter().rev().find(|e| CANCEL_EVENTS.contains(&e.code)).map(|e| e.code).or(self.pressed);
        taken
    }
    fn clear_events(&mut self) {}
    fn bink_frames(&mut self, _bink: u32) -> (u32, u32) {
        (self.c.stream.header.frames, self.c.stream.position() as u32)
    }
    fn bink_do_frame(&mut self, _bink: u32) {
        if self.decoded > 0 {
            self.c.late += 1;
        }
        if let Err(e) = self.c.stream.next_frame() {
            eprintln!("movies: {} frame {}: {e}", self.c.name, self.c.stream.position() - 1);
        }
        self.decoded += 1;
    }
    fn buffer_lock(&mut self, _buffer: u32) -> u32 {
        1
    }
    fn buffer_word(&mut self, _buffer: u32, _offset: u32) -> u32 {
        0
    }
    fn bink_copy_to_buffer(&mut self, _bink: u32, _pixels: u32, _pitch: u32, _height: u32, _x: u32, _y: u32, _surface: u32) {}
    fn buffer_unlock(&mut self, _buffer: u32) {}
    fn bink_get_rects(&mut self, _bink: u32, _surface: u32) -> u32 {
        1
    }
    fn buffer_blit(&mut self, _buffer: u32, _rects: u32, _count: u32) {}
    fn bink_next_frame(&mut self, _bink: u32) {}
    fn bink_wait(&mut self, _bink: u32) -> u32 {
        0
    }
    fn free_events(&mut self) {}
    fn peek_message(&mut self) -> bool {
        false
    }
    fn get_message(&mut self) -> bool {
        false
    }
    fn translate_message(&mut self) {}
    fn dispatch_message(&mut self, _m: &mut Internal) {}
    fn bink_get_summary(&mut self, _bink: u32) {}
}

/// The current frame on a device: rebuilt when the movie's size or the target's format changes.
#[derive(Default)]
pub struct Screen {
    gfx: Option<(Gfx, wgpu::TextureFormat, (u32, u32))>,
    uploaded: u64,
}

impl Screen {
    pub fn draw(&mut self, player: &Player, device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::TextureView, format: wgpu::TextureFormat, window: (u32, u32)) {
        let Some((_, size)) = player.current() else {
            // Between movies the window is black.
            clear(device, queue, target);
            return;
        };
        if !matches!(&self.gfx, Some((_, f, s)) if *f == format && *s == size) {
            self.gfx = Some((Gfx::new(device.clone(), queue.clone(), format, size), format, size));
            self.uploaded = 0;
        }
        let Some((gfx, _, _)) = &self.gfx else { return };
        if player.serial() != self.uploaded && !player.rgba().is_empty() {
            gfx.upload(player.rgba());
            self.uploaded = player.serial();
        }
        gfx.draw(target, window);
    }
}

fn clear(device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::TextureView) {
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("movie clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: target, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
    }
    queue.submit([encoder.finish()]);
}

/// RGBA `rgba` (a movie's frame) drawn as the game draws it into a `size` image, as PNG.
pub fn write_frame_png(device: &wgpu::Device, queue: &wgpu::Queue, rgba: &[u8], movie: (u32, u32), size: (u32, u32), out: &Path) -> Result<(), String> {
    let gfx = Gfx::new(device.clone(), queue.clone(), FORMAT_OFFSCREEN, movie);
    gfx.upload(rgba);
    let (width, height) = size;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("movie screenshot"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT_OFFSCREEN,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    gfx.draw(&target.create_view(&Default::default()), (width, height));
    let row = (width * 4).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some("movie readback"), size: (row * height) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: &target, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(height) } },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::Wait).map_err(|e| format!("GPU poll: {e}"))?;
    let mapped = slice.get_mapped_range();
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height as usize {
        pixels.extend_from_slice(&mapped[y * row as usize..][..(width * 4) as usize]);
    }
    drop(mapped);
    tsl_render::gpu::write_png(out, width, height, &pixels)
}

/// What a headless run does: a picture of a movie at a time, an Esc at a time.
#[derive(Clone, Debug, Default)]
pub struct Script {
    /// (movie, seconds, file)
    pub shots: Vec<(String, f64, PathBuf)>,
    /// (movie, seconds)
    pub skips: Vec<(String, f64)>,
    /// (movie, seconds, keymap.2da event): an input event pressed at a time.
    pub events: Vec<(String, f64, u32)>,
}

/// The list played with no window and no sound, the movie's clock stepping a frame at a time
/// (every frame decoded), `script`'s pictures taken and skips pressed on the way.
pub fn play_headless(game: &Path, items: Vec<Item>, size: (u32, u32), script: &Script) -> Result<Report, String> {
    let mut player = Player::new(game, items, Audio::None, false);
    let instance = tsl_render::gpu::preferred_wgpu_instance();
    let gpu = if script.shots.is_empty() { None } else { Some(pollster::block_on(Gfx::device(&instance, None))?) };
    let mut taken = vec![false; script.shots.len()];
    let mut skipped = vec![false; script.skips.len()];
    let mut pressed = vec![false; script.events.len()];
    while let Step::Playing { .. } = player.step(Clock::Virtual(1.0 / 30.0)) {
        let Some((name, movie)) = player.current().map(|(n, s)| (n.to_string(), s)) else { continue };
        let at = player.at();
        for (i, (n, t, file)) in script.shots.iter().enumerate() {
            if !taken[i] && n.eq_ignore_ascii_case(&name) && at >= *t {
                taken[i] = true;
                if let Some((device, queue)) = &gpu {
                    write_frame_png(device, queue, player.rgba(), movie, size, file)?;
                    println!("movies: picture of {name} at {at:.2} s: {}", file.display());
                }
            }
        }
        for (i, (n, t)) in script.skips.iter().enumerate() {
            if !skipped[i] && n.eq_ignore_ascii_case(&name) && at >= *t {
                skipped[i] = true;
                player.cancel("scripted Esc");
            }
        }
        for (i, (n, t, event)) in script.events.iter().enumerate() {
            if !pressed[i] && n.eq_ignore_ascii_case(&name) && at >= *t {
                pressed[i] = true;
                player.input_event(*event);
            }
        }
    }
    Ok(player.into_report())
}

struct Active {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    device_lost: Arc<AtomicBool>,
    minimized: bool,
}

impl Drop for Active {
    fn drop(&mut self) {
        let _ = self.device.poll(wgpu::PollType::Wait);
    }
}

struct App {
    player: Player,
    screen: Screen,
    instance: wgpu::Instance,
    active: Option<Active>,
    size: (u32, u32),
    title: String,
}

impl App {
    fn init_surface_and_device(instance: &wgpu::Instance, window: Arc<Window>) -> Result<Active, String> {
        let surface = instance.create_surface(window.clone()).map_err(|e| e.to_string())?;
        // Single robust adapter selection for both device creation and surface capabilities,
        // avoiding dual-GPU format mismatches on hybrid laptops.
        let adapter = pollster::block_on(tsl_render::gpu::request_adapter_robust(instance, Some(&surface)))?;
        let format = tsl_render::gpu::choose_surface_format(&surface, &adapter);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("redemption movie"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| format!("GPU device: {e}"))?;
        let device_lost = Arc::new(AtomicBool::new(false));
        tsl_render::gpu::install_device_guards(&device, device_lost.clone());
        let size = window.inner_size();
        let minimized = size.width == 0 || size.height == 0;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        if !minimized {
            surface.configure(&device, &config);
        }
        Ok(Active { window, surface, config, device, queue, device_lost, minimized })
    }

    fn recover_device(&mut self) -> bool {
        let Some(old) = self.active.take() else { return false };
        let window = old.window.clone();
        self.screen = Screen::default();
        drop(old);
        self.instance = tsl_render::gpu::preferred_wgpu_instance();
        match Self::init_surface_and_device(&self.instance, window) {
            Ok(active) => {
                self.active = Some(active);
                true
            }
            Err(e) => {
                eprintln!("movies: GPU recovery failed: {e}");
                false
            }
        }
    }
}

/// The list played in a window until it is over (or the window closes).
pub fn play_window(game: &Path, items: Vec<Item>, audio: Audio, size: (u32, u32), looping: bool) -> Result<Report, String> {
    let title = format!("Project Redemption — {}", items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(", "));
    let player = Player::new(game, items, audio, looping);
    let mut app = App { player, screen: Screen::default(), instance: tsl_render::gpu::preferred_wgpu_instance(), active: None, size, title };
    tsl_render::winit_loop::run(&mut app)?;
    Ok(app.player.into_report())
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.active.is_some() {
            return;
        }
        let attributes = Window::default_attributes().with_title(self.title.clone()).with_inner_size(winit::dpi::PhysicalSize::new(self.size.0, self.size.1));
        let setup = || -> Result<Active, String> {
            let window = tsl_render::winit_loop::window(event_loop, attributes)?;
            Self::init_surface_and_device(&self.instance, window)
        };
        match setup() {
            Ok(a) => self.active = Some(a),
            Err(e) => {
                eprintln!("error: {e}");
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            // The window closing is the movie window's Alt+F4 (the list cancelled
            // WM_CLOSE posted to the game's window).
            WindowEvent::CloseRequested => {
                if self.player.window_message(movie_window::WM_SYSKEYDOWN, movie_window::VK_F4, movie_window::ALT_DOWN, "window closed") {
                    event_loop.exit();
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    if event.physical_key == PhysicalKey::Code(KeyCode::Escape) {
                        self.player.window_message(movie_window::WM_KEYDOWN, movie_window::VK_ESCAPE, 0, "Esc");
                    } else if let PhysicalKey::Code(code) = event.physical_key
                        && let Some(e) = cancel_event_of(code)
                    {
                        self.player.input_event(e);
                    }
                }
            }
            // The movie window cancels on the left button's release (0x202; the right one's, 0x205,
            // with the buttons swapped).
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                self.player.window_message(movie_window::WM_LBUTTONUP, 0, 0, "left button");
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. } => {
                self.player.window_message(movie_window::WM_RBUTTONUP, 0, 0, "right button");
            }
            WindowEvent::Focused(focused) => {
                self.player.window_message(movie_window::WM_ACTIVATEAPP, focused as u32, 0, "focus");
            }
            WindowEvent::Resized(size) => {
                if let Some(a) = &mut self.active {
                    if size.width == 0 || size.height == 0 {
                        a.minimized = true;
                    } else {
                        a.minimized = false;
                        a.config.width = size.width;
                        a.config.height = size.height;
                        if !a.device_lost.load(Ordering::Relaxed) {
                            a.surface.configure(&a.device, &a.config);
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                if self.player.step(Clock::Wall(Instant::now())) == Step::Done {
                    event_loop.exit();
                    return;
                }
                if self.active.as_ref().is_some_and(|a| a.device_lost.load(Ordering::Relaxed)) {
                    if !self.recover_device() {
                        event_loop.exit();
                        return;
                    }
                }
                let Some(a) = &mut self.active else { return };
                if a.minimized {
                    return;
                }
                let frame = match a.surface.get_current_texture() {
                    Ok(f) => f,
                    Err(wgpu::SurfaceError::Outdated) => {
                        if !a.minimized && !a.device_lost.load(Ordering::Relaxed) {
                            a.surface.configure(&a.device, &a.config);
                        }
                        return;
                    }
                    Err(wgpu::SurfaceError::Timeout) => return,
                    Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::OutOfMemory | wgpu::SurfaceError::Other) => {
                        a.device_lost.store(true, Ordering::Relaxed);
                        return;
                    }
                };
                let view = frame.texture.create_view(&Default::default());
                self.screen.draw(&self.player, &a.device, &a.queue, &view, a.config.format, (a.config.width, a.config.height));
                frame.present();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(a) = &self.active
            && !a.minimized
        {
            a.window.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cancel_events_are_the_four_the_movie_loop_tests() {
        assert_eq!(CANCEL_EVENTS, [0x10, 0x11, 0x4d, 0x4e]);
        assert_eq!(cancel_event_of(KeyCode::KeyO), Some(0x10));
        assert_eq!(cancel_event_of(KeyCode::Space), Some(0x11));
        assert_eq!(cancel_event_of(KeyCode::ArrowUp), Some(0x4d));
        assert_eq!(cancel_event_of(KeyCode::ArrowDown), Some(0x4e));
        // Esc is the window procedure's (CancelMovie), Enter and the other keys are nobody's.
        assert_eq!(cancel_event_of(KeyCode::Escape), None);
        assert_eq!(cancel_event_of(KeyCode::Enter), None);
    }

    /// The four are rows of keymap.2da with the keys the table names (the `character` column).
    #[test]
    fn the_cancel_events_are_keymap_rows_for_those_keys() {
        let Some(dir) = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install) else { return };
        let Ok(mut res) = tsl_render::resources::Resources::new(&dir, None, tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let Some(t) = res.table("keymap") else { return };
        let row = |event: u32, name: &str, key: &str| {
            assert_eq!(t.get(event as usize, "name"), Some(name), "row {event:#x}");
            assert!(t.get(event as usize, "character").is_some_and(|c| c.eq_ignore_ascii_case(key)), "row {event:#x}");
        };
        row(0x10, "Options", "O");
        row(0x11, "MGshoot", "Space");
        row(0x4d, "ArrowUp", "UP");
        row(0x4e, "ArrowDown", "Down");
    }

    /// An unskippable movie ends on one of the events and not on another, while Esc leaves it.
    #[test]
    fn an_input_event_ends_a_movie_that_cannot_be_skipped() {
        let Some(dir) = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install) else { return };
        if !tsl_sim::movies::movie_file_exists(&dir, "leclogo") {
            return;
        }
        let items = vec![Item { name: "leclogo".into(), skippable: false }];
        let mut p = Player::new(&dir, items.clone(), Audio::None, false);
        assert!(matches!(p.step(Clock::Virtual(1.0 / 30.0)), Step::Playing { .. }));
        assert!(!p.cancel("Esc"), "Esc leaves an unskippable movie");
        assert!(!p.input_event(0x27), "the accept event isn't one of the four");
        assert!(p.input_event(0x11), "Space (MGshoot) ends it");
        assert_eq!(p.step(Clock::Virtual(1.0 / 30.0)), Step::Done);
        assert_eq!(p.into_report().skipped(), 1);
    }

    /// The window's events through rules (movie_window.rs): the left release and
    /// Escape end a skippable movie and leave an unskippable one, the right release does neither
    /// (the buttons not swapped), the focus lost stops it and the focus back plays it from the
    /// start, Alt+F4 (the window closing) cancels the whole list and asks the window to close.
    #[test]
    fn the_window_rules_skip_pause_and_close() {
        let Some(dir) = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install) else { return };
        if !tsl_sim::movies::movie_file_exists(&dir, "leclogo") {
            return;
        }
        let items = vec![Item { name: "leclogo".into(), skippable: false }, Item { name: "leclogo".into(), skippable: true }, Item { name: "leclogo".into(), skippable: true }];
        let mut p = Player::new(&dir, items, Audio::None, false);
        assert!(matches!(p.step(Clock::Virtual(1.0 / 30.0)), Step::Playing { .. }));
        assert!(!p.window_message(movie_window::WM_LBUTTONUP, 0, 0, "left button"));
        assert!(!p.window_message(movie_window::WM_KEYDOWN, movie_window::VK_ESCAPE, 0, "Esc"));
        assert_eq!(p.report().movies.len(), 0, "the first can't be skipped");
        p.window_message(movie_window::WM_ACTIVATEAPP, 0, 0, "focus");
        assert_eq!(p.internal().paused, 1);
        p.window_message(movie_window::WM_ACTIVATEAPP, 1, 0, "focus");
        assert_eq!((p.internal().paused, p.at()), (0, 0.0));
        p.finish(End::Finished);
        assert!(matches!(p.step(Clock::Virtual(1.0 / 30.0)), Step::Playing { .. }));
        assert!(!p.window_message(movie_window::WM_RBUTTONUP, 0, 0, "right button"));
        assert_eq!(p.report().movies.len(), 1);
        p.window_message(movie_window::WM_LBUTTONUP, 0, 0, "left button");
        assert_eq!(p.report().skipped(), 1);
        assert!(matches!(p.step(Clock::Virtual(1.0 / 30.0)), Step::Playing { .. }));
        assert!(p.window_message(movie_window::WM_SYSKEYDOWN, movie_window::VK_F4, movie_window::ALT_DOWN, "window closed"));
        assert_eq!(p.step(Clock::Virtual(1.0 / 30.0)), Step::Done);
        assert_eq!(p.into_report().skipped(), 2);
    }
}
