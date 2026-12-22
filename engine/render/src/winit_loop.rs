//! The process's one winit event loop.
//!
//! `run` keeps the one loop for the thread and runs each application on it in turn
//! (`run_app_on_demand`): an application gets `resumed` at its start as before, and its
//! `event_loop.exit` hands control back here with the loop kept for the next one.

use std::cell::RefCell;
use std::sync::Arc;

use winit::application::ApplicationHandler;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
use winit::window::{Icon, Window, WindowAttributes};

/// The Sacred Heart application icon embedded into `tsl-render` for winit window titlebars and
/// taskbar buttons.
pub fn app_icon() -> Option<Icon> {
    const BYTES: &[u8] = include_bytes!("../assets/redemption_64.png");
    let mut decoder = png::Decoder::new(std::io::Cursor::new(BYTES));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let bytes = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for px in bytes.chunks_exact(3) {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        _ => return None,
    };
    Icon::from_rgba(rgba, info.width, info.height).ok()
}

thread_local! {
    /// The loop, made at the first `run` (winit wants it on the main thread, which is where
    /// every caller is).
    static LOOP: RefCell<Option<EventLoop<()>>> = const { RefCell::new(None) };
    /// How many applications have run on it (the log's count).
    static RUNS: RefCell<u32> = const { RefCell::new(0) };
    /// The window the screens share (`window`).
    static WINDOW: RefCell<Option<Arc<Window>>> = const { RefCell::new(None) };
}

/// The process's window for screens that follow one another (the start-up movies, the legal screen, the main menu,
/// a movie picked in the Movies menu): made from `attributes` at the first call, and at a later one the same window
/// with their title, size and resizing set. The caller makes its own surface on it.
pub fn window(event_loop: &ActiveEventLoop, mut attributes: WindowAttributes) -> Result<Arc<Window>, String> {
    if attributes.window_icon.is_none()
        && let Some(icon) = app_icon()
    {
        attributes = attributes.with_window_icon(Some(icon));
    }
    WINDOW.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some(w) = slot.as_ref() {
            w.set_title(&attributes.title);
            w.set_resizable(attributes.resizable);
            if let Some(size) = attributes.inner_size {
                let _ = w.request_inner_size(size);
            }
            println!("window: the next screen in the window that is up ({})", attributes.title);
            return Ok(w.clone());
        }
        let w = Arc::new(event_loop.create_window(attributes).map_err(|e| e.to_string())?);
        *slot = Some(w.clone());
        Ok(w)
    })
}

/// The shared window taken down (nothing happens when there is none).
pub fn close_window() {
    WINDOW.with(|cell| {
        if let Some(w) = cell.borrow_mut().take() {
            // Hidden at once: winit destroys a window at the thread's next message pump, and none comes while this
            // process waits for the game it started (the window would stay on the desktop, not answering).
            w.set_visible(false);
            println!("window: the screens' window closed");
        }
    });
}

/// `app` on the process's event loop until it leaves it (`event_loop.exit`).
///
/// An application started from inside another one's handlers cannot run (the loop is busy):
/// that is an error here, where winit itself would refuse the second loop.
pub fn run<A: ApplicationHandler>(app: &mut A) -> Result<(), String> {
    LOOP.with(|cell| {
        let mut slot = cell.try_borrow_mut().map_err(|_| "the event loop is running another window (a window cannot be started from inside one)".to_string())?;
        if slot.is_none() {
            *slot = Some(EventLoop::new().map_err(|e| e.to_string())?);
        }
        let run = RUNS.with(|r| {
            *r.borrow_mut() += 1;
            *r.borrow()
        });
        if run > 1 {
            println!("window: the event loop runs again (screen {run} of this process)");
        }
        let event_loop = slot.as_mut().ok_or("no event loop")?;
        event_loop.run_app_on_demand(app).map_err(|e| e.to_string())
    })
}
